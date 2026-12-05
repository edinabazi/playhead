//! macOS CoreAudio Hardware Abstraction Layer (HAL) controls for audiophile bit-perfect output:
//! - Automatic hardware DAC sample-rate switching (`kAudioDevicePropertyNominalSampleRate`)
//! - Exclusive / "Hog" mode (`kAudioDevicePropertyHogMode`) with RAII Drop cleanup so the DAC is
//!   never left locked after pause, device switch, or process exit
//! - Integer-mode physical format inspection (`kAudioStreamPropertyPhysicalFormat`)
//!
//! Non-macOS targets compile to clean no-op stubs so cross-platform builds remain effortless.

/// A continuous or discrete nominal sample-rate range supported by a DAC.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SampleRateRange {
    pub min: f64,
    pub max: f64,
}

/// Picks the best hardware nominal sample rate for `source_rate` from `supported`:
/// 1. Exact match (`source_rate`), for zero-resampling bit-exact output.
/// 2. Lowest integer multiple (`2x`, `4x`) supported by the DAC (e.g., 44.1 -> 88.2 -> 176.4).
/// 3. `None` if the DAC supports neither an exact match nor a clean integer multiple.
pub fn best_matching_rate(source_rate: u32, supported: &[SampleRateRange]) -> Option<u32> {
    if source_rate == 0 || supported.is_empty() {
        return None;
    }
    let supports = |rate: u32| {
        let r = f64::from(rate);
        supported
            .iter()
            .any(|range| r >= range.min - 0.5 && r <= range.max + 0.5)
    };
    if supports(source_rate) {
        return Some(source_rate);
    }
    for multiplier in [2u32, 4u32] {
        if let Some(candidate) = source_rate.checked_mul(multiplier) {
            if candidate <= 768_000 && supports(candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// Hardware transport classification from CoreAudio `kAudioDevicePropertyTransportType`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransportKind {
    /// Wired direct hardware (USB DAC, Built-in, Thunderbolt, HDMI, DisplayPort, PCI, FireWire).
    DirectHardware,
    /// Bluetooth / Bluetooth LE (e.g. AirPods). Runs through macOS's wireless audio daemon and
    /// must stay in shared mode (hogging breaks A2DP audio routing).
    Bluetooth,
    /// AirPlay wireless output.
    AirPlay,
    /// Virtual / Aggregate / Unknown audio driver.
    #[default]
    Virtual,
}

impl TransportKind {
    /// Maps a CoreAudio `kAudioDevicePropertyTransportType` FourCC to a [`TransportKind`].
    pub fn from_fourcc(code: u32) -> Self {
        const BUILT_IN: u32 = u32::from_be_bytes(*b"bltn");
        const USB: u32 = u32::from_be_bytes(*b"usb ");
        const THUNDERBOLT: u32 = u32::from_be_bytes(*b"thun");
        const FIREWIRE: u32 = u32::from_be_bytes(*b"1394");
        const PCI: u32 = u32::from_be_bytes(*b"pci ");
        const HDMI: u32 = u32::from_be_bytes(*b"hdmi");
        const DISPLAYPORT: u32 = u32::from_be_bytes(*b"dprt");
        const BLUETOOTH: u32 = u32::from_be_bytes(*b"blue");
        const BLUETOOTH_LE: u32 = u32::from_be_bytes(*b"blea");
        const AIRPLAY: u32 = u32::from_be_bytes(*b"airp");

        match code {
            BUILT_IN | USB | THUNDERBOLT | FIREWIRE | PCI | HDMI | DISPLAYPORT => {
                Self::DirectHardware
            }
            BLUETOOTH | BLUETOOTH_LE => Self::Bluetooth,
            AIRPLAY => Self::AirPlay,
            _ => Self::Virtual,
        }
    }

    /// Only direct wired hardware supports Exclusive (Hog) Mode and DAC clock rate switching safely.
    pub fn supports_direct_hal(self) -> bool {
        self == Self::DirectHardware
    }

    pub fn label(self) -> Option<&'static str> {
        match self {
            Self::Bluetooth => Some("Bluetooth"),
            Self::AirPlay => Some("AirPlay"),
            Self::Virtual => Some("Virtual"),
            Self::DirectHardware => None,
        }
    }
}

/// Result of attempting to configure the hardware output device for a track.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HalStatus {
    pub exclusive_active: bool,
    pub integer_mode: bool,
    pub hardware_rate: Option<u32>,
    pub transport: TransportKind,
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::c_void;
    use std::ptr;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::{best_matching_rate, HalStatus, SampleRateRange, TransportKind};

    type OSStatus = i32;
    type AudioObjectID = u32;
    type AudioDeviceID = AudioObjectID;
    type AudioObjectPropertySelector = u32;
    type AudioObjectPropertyScope = u32;
    type AudioObjectPropertyElement = u32;

    const AUDIO_OBJECT_SYSTEM: AudioObjectID = 1;
    const SCOPE_GLOBAL: AudioObjectPropertyScope = u32::from_be_bytes(*b"glob");
    const SCOPE_OUTPUT: AudioObjectPropertyScope = u32::from_be_bytes(*b"outp");
    const ELEMENT_MAIN: AudioObjectPropertyElement = 0;

    const PROP_DEFAULT_OUTPUT: AudioObjectPropertySelector = u32::from_be_bytes(*b"dOut");
    const PROP_DEVICES: AudioObjectPropertySelector = u32::from_be_bytes(*b"dev#");
    const PROP_NAME: AudioObjectPropertySelector = u32::from_be_bytes(*b"lnam");
    const PROP_STREAM_CONFIG: AudioObjectPropertySelector = u32::from_be_bytes(*b"slay");
    const PROP_NOMINAL_RATE: AudioObjectPropertySelector = u32::from_be_bytes(*b"nsrt");
    const PROP_AVAILABLE_RATES: AudioObjectPropertySelector = u32::from_be_bytes(*b"nsr#");
    const PROP_HOG_MODE: AudioObjectPropertySelector = u32::from_be_bytes(*b"oink");
    const PROP_TRANSPORT_TYPE: AudioObjectPropertySelector = u32::from_be_bytes(*b"tran");
    const PROP_STREAMS: AudioObjectPropertySelector = u32::from_be_bytes(*b"stm#");
    const PROP_PHYSICAL_FORMAT: AudioObjectPropertySelector = u32::from_be_bytes(*b"pft ");

    const AUDIO_FORMAT_LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
    const AUDIO_FORMAT_FLAG_IS_FLOAT: u32 = 1 << 0;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct AudioObjectPropertyAddress {
        selector: AudioObjectPropertySelector,
        scope: AudioObjectPropertyScope,
        element: AudioObjectPropertyElement,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct AudioValueRange {
        minimum: f64,
        maximum: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct AudioStreamBasicDescription {
        sample_rate: f64,
        format_id: u32,
        format_flags: u32,
        bytes_per_packet: u32,
        frames_per_packet: u32,
        bytes_per_frame: u32,
        channels_per_frame: u32,
        bits_per_channel: u32,
        reserved: u32,
    }

    #[link(name = "CoreAudio", kind = "framework")]
    extern "C" {
        fn AudioObjectGetPropertyDataSize(
            object_id: AudioObjectID,
            address: *const AudioObjectPropertyAddress,
            qualifier_data_size: u32,
            qualifier_data: *const c_void,
            out_data_size: *mut u32,
        ) -> OSStatus;

        fn AudioObjectGetPropertyData(
            object_id: AudioObjectID,
            address: *const AudioObjectPropertyAddress,
            qualifier_data_size: u32,
            qualifier_data: *const c_void,
            io_data_size: *mut u32,
            out_data: *mut c_void,
        ) -> OSStatus;

        fn AudioObjectSetPropertyData(
            object_id: AudioObjectID,
            address: *const AudioObjectPropertyAddress,
            qualifier_data_size: u32,
            qualifier_data: *const c_void,
            in_data_size: u32,
            in_data: *const c_void,
        ) -> OSStatus;

        fn AudioObjectHasProperty(
            object_id: AudioObjectID,
            address: *const AudioObjectPropertyAddress,
        ) -> u8;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringGetCString(
            the_string: *const c_void,
            buffer: *mut i8,
            buffer_size: isize,
            encoding: u32,
        ) -> u8;
        fn CFRelease(cf: *const c_void);
    }

    const CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

    fn addr(selector: u32, scope: u32) -> AudioObjectPropertyAddress {
        AudioObjectPropertyAddress {
            selector,
            scope,
            element: ELEMENT_MAIN,
        }
    }

    fn device_name(device_id: AudioDeviceID) -> Option<String> {
        let a = addr(PROP_NAME, SCOPE_GLOBAL);
        let mut cf_str: *const c_void = ptr::null();
        let mut size = std::mem::size_of::<*const c_void>() as u32;
        let status = unsafe {
            AudioObjectGetPropertyData(
                device_id,
                &a,
                0,
                ptr::null(),
                &mut size,
                (&mut cf_str as *mut *const c_void).cast(),
            )
        };
        if status != 0 || cf_str.is_null() {
            return None;
        }
        let mut buf = [0i8; 256];
        let ok = unsafe {
            CFStringGetCString(
                cf_str,
                buf.as_mut_ptr(),
                buf.len() as isize,
                CF_STRING_ENCODING_UTF8,
            )
        };
        unsafe { CFRelease(cf_str) };
        if ok == 0 {
            return None;
        }
        let cstr = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) };
        cstr.to_str().ok().map(str::to_string)
    }

    fn has_output_channels(device_id: AudioDeviceID) -> bool {
        let a = addr(PROP_STREAM_CONFIG, SCOPE_OUTPUT);
        let mut size = 0u32;
        let status =
            unsafe { AudioObjectGetPropertyDataSize(device_id, &a, 0, ptr::null(), &mut size) };
        if status != 0 || size < 16 {
            return false;
        }
        let mut raw = vec![0u8; size as usize];
        let status = unsafe {
            AudioObjectGetPropertyData(
                device_id,
                &a,
                0,
                ptr::null(),
                &mut size,
                raw.as_mut_ptr().cast(),
            )
        };
        if status != 0 {
            return false;
        }
        // AudioBufferList: u32 mNumberBuffers at offset 0.
        let num_buffers = u32::from_ne_bytes([raw[0], raw[1], raw[2], raw[3]]);
        num_buffers > 0
    }

    fn find_device_id(preferred_name: Option<&str>) -> Option<AudioDeviceID> {
        if let Some(wanted) = preferred_name {
            let a = addr(PROP_DEVICES, SCOPE_GLOBAL);
            let mut size = 0u32;
            let status = unsafe {
                AudioObjectGetPropertyDataSize(AUDIO_OBJECT_SYSTEM, &a, 0, ptr::null(), &mut size)
            };
            if status == 0 && size >= 4 {
                let count = size as usize / std::mem::size_of::<AudioDeviceID>();
                let mut ids = vec![0u32; count];
                let status = unsafe {
                    AudioObjectGetPropertyData(
                        AUDIO_OBJECT_SYSTEM,
                        &a,
                        0,
                        ptr::null(),
                        &mut size,
                        ids.as_mut_ptr().cast(),
                    )
                };
                if status == 0 {
                    for id in ids {
                        if has_output_channels(id) && device_name(id).as_deref() == Some(wanted) {
                            return Some(id);
                        }
                    }
                }
            }
        }
        let a = addr(PROP_DEFAULT_OUTPUT, SCOPE_GLOBAL);
        let mut device_id: AudioDeviceID = 0;
        let mut size = std::mem::size_of::<AudioDeviceID>() as u32;
        let status = unsafe {
            AudioObjectGetPropertyData(
                AUDIO_OBJECT_SYSTEM,
                &a,
                0,
                ptr::null(),
                &mut size,
                (&mut device_id as *mut AudioDeviceID).cast(),
            )
        };
        (status == 0 && device_id != 0).then_some(device_id)
    }

    fn transport_kind(device_id: AudioDeviceID) -> TransportKind {
        let a = addr(PROP_TRANSPORT_TYPE, SCOPE_GLOBAL);
        let mut code: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let status = unsafe {
            AudioObjectGetPropertyData(
                device_id,
                &a,
                0,
                ptr::null(),
                &mut size,
                (&mut code as *mut u32).cast(),
            )
        };
        if status != 0 {
            TransportKind::Virtual
        } else {
            TransportKind::from_fourcc(code)
        }
    }

    fn nominal_sample_rate(device_id: AudioDeviceID) -> Option<u32> {
        let a = addr(PROP_NOMINAL_RATE, SCOPE_GLOBAL);
        let mut rate = 0.0f64;
        let mut size = std::mem::size_of::<f64>() as u32;
        let status = unsafe {
            AudioObjectGetPropertyData(
                device_id,
                &a,
                0,
                ptr::null(),
                &mut size,
                (&mut rate as *mut f64).cast(),
            )
        };
        (status == 0 && rate > 0.0).then_some(rate.round() as u32)
    }

    fn available_sample_rates(device_id: AudioDeviceID) -> Vec<SampleRateRange> {
        let a = addr(PROP_AVAILABLE_RATES, SCOPE_GLOBAL);
        let mut size = 0u32;
        let status =
            unsafe { AudioObjectGetPropertyDataSize(device_id, &a, 0, ptr::null(), &mut size) };
        if status != 0 || size == 0 {
            return Vec::new();
        }
        let count = size as usize / std::mem::size_of::<AudioValueRange>();
        let mut ranges = vec![
            AudioValueRange {
                minimum: 0.0,
                maximum: 0.0,
            };
            count
        ];
        let status = unsafe {
            AudioObjectGetPropertyData(
                device_id,
                &a,
                0,
                ptr::null(),
                &mut size,
                ranges.as_mut_ptr().cast(),
            )
        };
        if status != 0 {
            return Vec::new();
        }
        ranges
            .into_iter()
            .map(|r| SampleRateRange {
                min: r.minimum,
                max: r.maximum,
            })
            .collect()
    }

    fn set_nominal_sample_rate(device_id: AudioDeviceID, target_hz: u32) -> bool {
        if nominal_sample_rate(device_id) == Some(target_hz) {
            return true;
        }
        let a = addr(PROP_NOMINAL_RATE, SCOPE_GLOBAL);
        let rate = f64::from(target_hz);
        let status = unsafe {
            AudioObjectSetPropertyData(
                device_id,
                &a,
                0,
                ptr::null(),
                std::mem::size_of::<f64>() as u32,
                (&rate as *const f64).cast(),
            )
        };
        if status != 0 {
            return false;
        }
        // Wait briefly for the USB/CoreAudio DAC clock to lock onto the new nominal rate.
        let deadline = Instant::now() + Duration::from_millis(350);
        while Instant::now() < deadline {
            if nominal_sample_rate(device_id) == Some(target_hz) {
                return true;
            }
            thread::sleep(Duration::from_millis(15));
        }
        nominal_sample_rate(device_id) == Some(target_hz)
    }

    fn is_integer_physical_format(device_id: AudioDeviceID) -> bool {
        let a = addr(PROP_STREAMS, SCOPE_OUTPUT);
        let mut size = 0u32;
        if unsafe { AudioObjectGetPropertyDataSize(device_id, &a, 0, ptr::null(), &mut size) } != 0
            || size < 4
        {
            return false;
        }
        let count = size as usize / std::mem::size_of::<AudioObjectID>();
        let mut streams = vec![0u32; count];
        if unsafe {
            AudioObjectGetPropertyData(
                device_id,
                &a,
                0,
                ptr::null(),
                &mut size,
                streams.as_mut_ptr().cast(),
            )
        } != 0
        {
            return false;
        }
        let Some(&stream_id) = streams.first() else {
            return false;
        };
        let pa = addr(PROP_PHYSICAL_FORMAT, SCOPE_GLOBAL);
        let mut desc = AudioStreamBasicDescription::default();
        let mut desc_size = std::mem::size_of::<AudioStreamBasicDescription>() as u32;
        if unsafe {
            AudioObjectGetPropertyData(
                stream_id,
                &pa,
                0,
                ptr::null(),
                &mut desc_size,
                (&mut desc as *mut AudioStreamBasicDescription).cast(),
            )
        } != 0
        {
            return false;
        }
        desc.format_id == AUDIO_FORMAT_LINEAR_PCM
            && (desc.format_flags & AUDIO_FORMAT_FLAG_IS_FLOAT) == 0
    }

    /// RAII guard for CoreAudio Exclusive / Hog Mode (`kAudioDevicePropertyHogMode`).
    /// Dropping the guard always releases the device back to macOS (`pid = -1`).
    pub struct HogGuard {
        device_id: AudioDeviceID,
    }

    impl HogGuard {
        pub fn acquire(device_id: AudioDeviceID) -> Option<Self> {
            let a = addr(PROP_HOG_MODE, SCOPE_OUTPUT);
            if unsafe { AudioObjectHasProperty(device_id, &a) } == 0 {
                return None;
            }
            let pid = std::process::id() as i32;
            let status = unsafe {
                AudioObjectSetPropertyData(
                    device_id,
                    &a,
                    0,
                    ptr::null(),
                    std::mem::size_of::<i32>() as u32,
                    (&pid as *const i32).cast(),
                )
            };
            if status != 0 {
                return None;
            }
            // Verify we actually hold the hog lock.
            let mut owner: i32 = -1;
            let mut size = std::mem::size_of::<i32>() as u32;
            let check = unsafe {
                AudioObjectGetPropertyData(
                    device_id,
                    &a,
                    0,
                    ptr::null(),
                    &mut size,
                    (&mut owner as *mut i32).cast(),
                )
            };
            if check == 0 && owner == pid {
                Some(Self { device_id })
            } else {
                None
            }
        }
    }

    impl Drop for HogGuard {
        fn drop(&mut self) {
            let a = addr(PROP_HOG_MODE, SCOPE_OUTPUT);
            let release_pid: i32 = -1;
            unsafe {
                let _ = AudioObjectSetPropertyData(
                    self.device_id,
                    &a,
                    0,
                    ptr::null(),
                    std::mem::size_of::<i32>() as u32,
                    (&release_pid as *const i32).cast(),
                );
            }
        }
    }

    /// Applies requested Exclusive Mode and Auto Sample-Rate Switching to the target CoreAudio
    /// output device before `cpal` opens the audio stream.
    ///
    /// Wireless and virtual transports (Bluetooth / AirPods, AirPlay, virtual/aggregate drivers)
    /// are intentionally kept in shared mode because hogging or switching their clock breaks
    /// macOS's wireless audio routing daemon.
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
        if !transport.supports_direct_hal() {
            return (
                None,
                HalStatus {
                    exclusive_active: false,
                    integer_mode: false,
                    hardware_rate: nominal_sample_rate(device_id),
                    transport,
                },
            );
        }
        if auto_sample_rate {
            if let Some(src) = source_rate {
                let ranges = available_sample_rates(device_id);
                if let Some(best) = best_matching_rate(src, &ranges) {
                    let _ = set_nominal_sample_rate(device_id, best);
                }
            }
        }
        let hog = if exclusive {
            HogGuard::acquire(device_id)
        } else {
            None
        };
        let status = HalStatus {
            exclusive_active: hog.is_some(),
            integer_mode: is_integer_physical_format(device_id),
            hardware_rate: nominal_sample_rate(device_id),
            transport,
        };
        (hog, status)
    }

    pub fn is_supported() -> bool {
        true
    }
}

#[cfg(not(target_os = "macos"))]
mod fallback {
    use super::HalStatus;

    pub struct HogGuard;

    pub fn prepare_output(
        _preferred_device: Option<&str>,
        _source_rate: Option<u32>,
        _exclusive: bool,
        _auto_sample_rate: bool,
    ) -> (Option<HogGuard>, HalStatus) {
        (None, HalStatus::default())
    }

    pub fn is_supported() -> bool {
        false
    }
}

#[cfg(target_os = "macos")]
pub use macos::{is_supported, prepare_output, HogGuard};
#[cfg(not(target_os = "macos"))]
pub use fallback::{is_supported, prepare_output, HogGuard};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_exact_sample_rate_first() {
        let dac = [
            SampleRateRange { min: 44_100.0, max: 44_100.0 },
            SampleRateRange { min: 48_000.0, max: 48_000.0 },
            SampleRateRange { min: 88_200.0, max: 88_200.0 },
            SampleRateRange { min: 96_000.0, max: 96_000.0 },
            SampleRateRange { min: 192_000.0, max: 192_000.0 },
        ];
        assert_eq!(best_matching_rate(44_100, &dac), Some(44_100));
        assert_eq!(best_matching_rate(96_000, &dac), Some(96_000));
        assert_eq!(best_matching_rate(192_000, &dac), Some(192_000));
    }

    #[test]
    fn falls_back_to_lowest_integer_multiple_when_exact_rate_unavailable() {
        let dac_only_high = [
            SampleRateRange { min: 88_200.0, max: 88_200.0 },
            SampleRateRange { min: 176_400.0, max: 176_400.0 },
            SampleRateRange { min: 192_000.0, max: 192_000.0 },
        ];
        assert_eq!(best_matching_rate(44_100, &dac_only_high), Some(88_200));
        assert_eq!(best_matching_rate(96_000, &dac_only_high), Some(192_000));
        assert_eq!(best_matching_rate(32_000, &dac_only_high), None);
    }

    #[test]
    fn handles_continuous_sample_rate_range() {
        let continuous = [SampleRateRange { min: 44_100.0, max: 384_000.0 }];
        assert_eq!(best_matching_rate(176_400, &continuous), Some(176_400));
    }

    #[test]
    fn skips_direct_hal_for_bluetooth_airplay_and_virtual_devices() {
        assert!(TransportKind::from_fourcc(u32::from_be_bytes(*b"usb ")).supports_direct_hal());
        assert!(TransportKind::from_fourcc(u32::from_be_bytes(*b"bltn")).supports_direct_hal());
        assert!(TransportKind::from_fourcc(u32::from_be_bytes(*b"thun")).supports_direct_hal());

        let bt = TransportKind::from_fourcc(u32::from_be_bytes(*b"blue"));
        assert_eq!(bt, TransportKind::Bluetooth);
        assert!(!bt.supports_direct_hal());

        let ble = TransportKind::from_fourcc(u32::from_be_bytes(*b"blea"));
        assert_eq!(ble, TransportKind::Bluetooth);
        assert!(!ble.supports_direct_hal());

        let airplay = TransportKind::from_fourcc(u32::from_be_bytes(*b"airp"));
        assert_eq!(airplay, TransportKind::AirPlay);
        assert!(!airplay.supports_direct_hal());

        let virt = TransportKind::from_fourcc(u32::from_be_bytes(*b"virt"));
        assert!(!virt.supports_direct_hal());
    }
}
