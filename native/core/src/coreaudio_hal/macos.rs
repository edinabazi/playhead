//! The CoreAudio calls behind `coreaudio_hal`, macOS only: finding the device, switching its
//! sample rate (and putting it back), exclusive "hog" access, and its physical format.

mod ffi;
mod format;

use std::collections::HashMap;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use ffi::{
    addr, get, get_bytes, get_string, get_vec, has, set, AudioDeviceID, AudioValueRange,
    AUDIO_OBJECT_SYSTEM, PROP_AVAILABLE_RATES, PROP_DEFAULT_OUTPUT, PROP_DEVICES, PROP_HOG_MODE,
    PROP_NAME, PROP_NOMINAL_RATE, PROP_STREAM_CONFIG, PROP_TRANSPORT_TYPE, SCOPE_GLOBAL,
    SCOPE_OUTPUT,
};

use super::{best_matching_rate, HalStatus, SampleRateRange, TransportKind};

/// How long a DAC gets to lock onto a new sample rate. USB DACs can take over a second.
const RATE_LOCK_TIMEOUT: Duration = Duration::from_millis(1500);

/// Each device's sample rate from before Playhead first changed it, to restore on release.
static ORIGINAL_RATES: Mutex<Option<HashMap<AudioDeviceID, u32>>> = Mutex::new(None);

fn device_name(device_id: AudioDeviceID) -> Option<String> {
    get_string(device_id, addr(PROP_NAME, SCOPE_GLOBAL))
}

fn has_output_channels(device_id: AudioDeviceID) -> bool {
    // AudioBufferList: u32 mNumberBuffers first.
    let raw = get_bytes(device_id, addr(PROP_STREAM_CONFIG, SCOPE_OUTPUT));
    raw.len() >= 4 && u32::from_ne_bytes([raw[0], raw[1], raw[2], raw[3]]) > 0
}

fn default_output() -> Option<AudioDeviceID> {
    get::<AudioDeviceID>(AUDIO_OBJECT_SYSTEM, addr(PROP_DEFAULT_OUTPUT, SCOPE_GLOBAL))
        .filter(|&id| id != 0)
}

/// The device called `preferred_name`, or the system default when there is no name. A name
/// that matches nothing finds nothing, so a missing device is never confused with the default.
fn find_device_id(preferred_name: Option<&str>) -> Option<AudioDeviceID> {
    let Some(wanted) = preferred_name else {
        return default_output();
    };
    get_vec::<AudioDeviceID>(AUDIO_OBJECT_SYSTEM, addr(PROP_DEVICES, SCOPE_GLOBAL))
        .into_iter()
        .find(|&id| has_output_channels(id) && device_name(id).as_deref() == Some(wanted))
}

fn transport_kind(device_id: AudioDeviceID) -> TransportKind {
    get::<u32>(device_id, addr(PROP_TRANSPORT_TYPE, SCOPE_GLOBAL))
        .map(TransportKind::from_fourcc)
        .unwrap_or(TransportKind::Virtual)
}

/// Built-in Mac speakers always run through Apple's speaker processing (EQ and protection), so
/// what reaches the drivers is never the file's samples.
fn os_processes(device_id: AudioDeviceID) -> bool {
    const BUILT_IN: u32 = u32::from_be_bytes(*b"bltn");
    get::<u32>(device_id, addr(PROP_TRANSPORT_TYPE, SCOPE_GLOBAL)) == Some(BUILT_IN)
        && device_name(device_id).is_some_and(|name| name.to_lowercase().contains("speaker"))
}

fn nominal_sample_rate(device_id: AudioDeviceID) -> Option<u32> {
    get::<f64>(device_id, addr(PROP_NOMINAL_RATE, SCOPE_GLOBAL))
        .filter(|rate| *rate > 0.0)
        .map(|rate| rate.round() as u32)
}

fn available_sample_rates(device_id: AudioDeviceID) -> Vec<SampleRateRange> {
    get_vec::<AudioValueRange>(device_id, addr(PROP_AVAILABLE_RATES, SCOPE_GLOBAL))
        .into_iter()
        .map(|range| SampleRateRange {
            min: range.minimum,
            max: range.maximum,
        })
        .collect()
}

/// Sets the DAC's clock and waits for it to lock. Remembers the rate it had before Playhead
/// first touched it, so `restore_sample_rates` can put it back.
fn set_nominal_sample_rate(device_id: AudioDeviceID, target_hz: u32) -> bool {
    let Some(current) = nominal_sample_rate(device_id) else {
        return false;
    };
    if current == target_hz {
        return true;
    }
    if let Ok(mut originals) = ORIGINAL_RATES.lock() {
        originals
            .get_or_insert_with(HashMap::new)
            .entry(device_id)
            .or_insert(current);
    }
    if !set(
        device_id,
        addr(PROP_NOMINAL_RATE, SCOPE_GLOBAL),
        &f64::from(target_hz),
    ) {
        return false;
    }
    let deadline = Instant::now() + RATE_LOCK_TIMEOUT;
    while Instant::now() < deadline {
        if nominal_sample_rate(device_id) == Some(target_hz) {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let locked = nominal_sample_rate(device_id) == Some(target_hz);
    if !locked {
        eprintln!("The DAC did not switch to {target_hz} Hz in time");
    }
    locked
}

/// Puts every DAC whose rate Playhead changed back to the rate it had before.
pub fn restore_sample_rates() {
    let originals = ORIGINAL_RATES
        .lock()
        .ok()
        .and_then(|mut originals| originals.take());
    for (device_id, rate) in originals.into_iter().flatten() {
        if nominal_sample_rate(device_id).is_some_and(|now| now != rate) {
            let _ = set(
                device_id,
                addr(PROP_NOMINAL_RATE, SCOPE_GLOBAL),
                &f64::from(rate),
            );
        }
    }
}

fn hog_owner(device_id: AudioDeviceID) -> Option<i32> {
    get::<i32>(device_id, addr(PROP_HOG_MODE, SCOPE_OUTPUT))
}

/// Exclusive ("hog") access to a device, released when dropped.
///
/// Writing the hog property toggles it: it releases hog if this process holds it and takes it
/// if nobody does. So both taking and releasing check the owner first.
pub struct HogGuard {
    device_id: AudioDeviceID,
}

/// Why exclusive access wasn't taken.
enum HogRefusal {
    /// Another app holds it.
    Busy,
    /// The device doesn't offer it, or refused.
    Unavailable,
}

impl HogGuard {
    fn acquire(device_id: AudioDeviceID) -> Result<Self, HogRefusal> {
        let address = addr(PROP_HOG_MODE, SCOPE_OUTPUT);
        if !has(device_id, address) {
            return Err(HogRefusal::Unavailable);
        }
        let pid = std::process::id() as i32;
        match hog_owner(device_id) {
            Some(owner) if owner == pid => return Ok(Self { device_id }),
            Some(owner) if owner != -1 => return Err(HogRefusal::Busy),
            _ => {}
        }
        if !set(device_id, address, &pid) {
            return Err(HogRefusal::Unavailable);
        }
        match hog_owner(device_id) {
            Some(owner) if owner == pid => Ok(Self { device_id }),
            Some(owner) if owner != -1 => Err(HogRefusal::Busy),
            _ => Err(HogRefusal::Unavailable),
        }
    }
}

impl Drop for HogGuard {
    fn drop(&mut self) {
        // Only write when we still own it: on a device nobody hogs, the write would take it.
        if hog_owner(self.device_id) == Some(std::process::id() as i32) {
            let _ = set(self.device_id, addr(PROP_HOG_MODE, SCOPE_OUTPUT), &-1i32);
        }
    }
}

/// Applies exclusive mode and sample-rate matching to the output device before `cpal` opens
/// its stream. Exclusive access is taken first, so no other app can change the rate between.
///
/// Wireless and virtual transports (Bluetooth / AirPods, AirPlay, virtual/aggregate drivers)
/// stay shared: hogging or re-clocking them breaks macOS's wireless audio routing.
pub fn prepare_output(
    preferred_device: Option<&str>,
    source_rate: Option<u32>,
    exclusive: bool,
    auto_sample_rate: bool,
) -> (Option<HogGuard>, HalStatus) {
    let Some(device_id) = find_device_id(preferred_device) else {
        return (None, HalStatus::default());
    };
    let transport = transport_kind(device_id);
    let mut status = HalStatus {
        device_id,
        transport,
        os_processing: os_processes(device_id),
        ..HalStatus::default()
    };
    if !transport.supports_direct_hal() {
        status.hardware_rate = nominal_sample_rate(device_id);
        return (None, status);
    }
    let hog = if exclusive {
        match HogGuard::acquire(device_id) {
            Ok(guard) => Some(guard),
            Err(HogRefusal::Busy) => {
                status.exclusive_blocked = true;
                None
            }
            Err(HogRefusal::Unavailable) => None,
        }
    } else {
        None
    };
    if auto_sample_rate {
        if let Some(best) =
            source_rate.and_then(|src| best_matching_rate(src, &available_sample_rates(device_id)))
        {
            set_nominal_sample_rate(device_id, best);
        }
    }
    status.exclusive_active = hog.is_some();
    status.hardware_rate = nominal_sample_rate(device_id);
    (hog, status)
}

/// Reads (and, with exclusive access, deepens) the format the DAC runs at once `cpal` has
/// opened its stream, which may have changed it.
pub fn settle_output_format(status: &mut HalStatus) {
    if status.device_id == 0 {
        return;
    }
    let format = match (
        status.exclusive_active,
        nominal_sample_rate(status.device_id),
    ) {
        (true, Some(rate)) => format::raise_physical_format(status.device_id, rate),
        _ => format::physical_format(status.device_id),
    };
    status.bit_depth = format.map(|format| format.bits);
    status.float_output = format.is_some_and(|format| format.float);
    status.integer_mode = format.is_some_and(|format| !format.float);
}

pub fn is_supported() -> bool {
    true
}
