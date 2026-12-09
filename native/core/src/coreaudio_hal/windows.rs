//! Windows WASAPI endpoint discovery and hardware transport inspection.
//!
//! Unlike macOS CoreAudio (which toggles hog mode and sample rate out-of-band around a `cpal`
//! stream), Windows WASAPI requires opening the audio stream itself in
//! `AUDCLNT_SHAREMODE_EXCLUSIVE` (implemented in `playback::wasapi_exclusive`). This module
//! handles endpoint lookup, COM initialization, transport classification (Bluetooth vs wired DAC vs
//! virtual), and shared-mode mix-format inspection so both shared and exclusive streams share one
//! source of truth.

use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_EnumeratorName, DEVPKEY_Device_FriendlyName,
};
use windows::Win32::Foundation::{DEVPROPKEY, PROPERTYKEY};
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    PKEY_AudioEndpoint_FormFactor, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Variant::{VT_LPWSTR, VT_UI4};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

use super::{HalStatus, TransportKind};

/// Empty placeholder matching macOS's `HogGuard`; on Windows exclusive ownership lives on the
/// `IAudioClient` inside `WasapiExclusiveStream` and releases automatically on drop.
pub struct HogGuard;

/// RAII COM apartment guard for the current thread.
///
/// Calls `CoInitializeEx(COINIT_MULTITHREADED)` on creation and balances it with `CoUninitialize`
/// on drop iff `CoInitializeEx` succeeded (`S_OK` or `S_FALSE`). When the thread already
/// initialized COM in another apartment (`RPC_E_CHANGED_MODE`), `owns` is `false` so drop leaves
/// the caller's apartment intact.
///
/// Always declare `ComGuard` **before** any COM interfaces in the same scope so Rust drops all
/// COM pointers before `CoUninitialize` runs.
pub(crate) struct ComGuard {
    owns: bool,
}

impl ComGuard {
    pub(crate) fn new() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self { owns: hr.is_ok() }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.owns {
            unsafe { CoUninitialize() };
        }
    }
}

fn devprop_to_propkey(key: DEVPROPKEY) -> PROPERTYKEY {
    PROPERTYKEY {
        fmtid: key.fmtid,
        pid: key.pid,
    }
}

fn read_prop_string(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    let mut prop = unsafe { store.GetValue(key).ok()? };
    let result = unsafe {
        if prop.Anonymous.Anonymous.vt == VT_LPWSTR {
            let ptr = prop.Anonymous.Anonymous.Anonymous.pwszVal;
            if ptr.is_null() {
                None
            } else {
                ptr.to_string().ok()
            }
        } else {
            None
        }
    };
    let _ = unsafe { PropVariantClear(&mut prop) };
    result
}

fn read_prop_u32(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<u32> {
    let mut prop = unsafe { store.GetValue(key).ok()? };
    let result = unsafe {
        if prop.Anonymous.Anonymous.vt == VT_UI4 {
            Some(prop.Anonymous.Anonymous.Anonymous.ulVal)
        } else {
            None
        }
    };
    let _ = unsafe { PropVariantClear(&mut prop) };
    result
}

/// Reads the endpoint's friendly name (matching `cpal`'s `DeviceDescription::name()`).
pub(crate) fn endpoint_name(device: &IMMDevice) -> Option<String> {
    let store = unsafe { device.OpenPropertyStore(STGM_READ).ok()? };
    let friendly = read_prop_string(&store, &devprop_to_propkey(DEVPKEY_Device_FriendlyName));
    friendly.or_else(|| read_prop_string(&store, &devprop_to_propkey(DEVPKEY_Device_DeviceDesc)))
}

/// Classifies an endpoint's hardware transport (wired DAC vs Bluetooth vs virtual).
pub(crate) fn endpoint_transport(device: &IMMDevice) -> TransportKind {
    let Ok(store) = (unsafe { device.OpenPropertyStore(STGM_READ) }) else {
        return TransportKind::Virtual;
    };
    let enumerator = read_prop_string(&store, &devprop_to_propkey(DEVPKEY_Device_EnumeratorName));
    let form_factor = read_prop_u32(&store, &PKEY_AudioEndpoint_FormFactor);
    TransportKind::from_windows_properties(enumerator.as_deref(), form_factor)
}

/// Finds the active Windows render endpoint matching `preferred_name`, or the default console
/// render endpoint when `preferred_name` is `None` (or no longer present).
///
/// Caller must hold a live [`ComGuard`] on the current thread.
pub(crate) fn find_endpoint(preferred_name: Option<&str>) -> Option<IMMDevice> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()? };
    if let Some(wanted) = preferred_name {
        if let Ok(collection) =
            unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
        {
            if let Ok(count) = unsafe { collection.GetCount() } {
                for index in 0..count {
                    if let Ok(device) = unsafe { collection.Item(index) } {
                        if endpoint_name(&device).as_deref() == Some(wanted) {
                            return Some(device);
                        }
                    }
                }
            }
        }
    }
    unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok() }
}

/// Inspects the endpoint's shared-mode mix sample rate.
fn inspect_mix_rate(device: &IMMDevice) -> Option<u32> {
    let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None).ok()? };
    let mix_ptr = unsafe { client.GetMixFormat().ok()? };
    if mix_ptr.is_null() {
        return None;
    }
    let rate = unsafe { (*mix_ptr).nSamplesPerSec };
    unsafe { CoTaskMemFree(Some(mix_ptr as *const _)) };
    (rate > 0).then_some(rate)
}

/// Inspects the Windows output endpoint for shared playback.
///
/// When `exclusive` is enabled on a direct wired device, `Output::build` opens a dedicated
/// `WasapiExclusiveStream` instead of using this shared `HalStatus`. In shared mode Windows mixes
/// internally in float before converting to the endpoint's configured format, so `bit_depth` is
/// left `None` rather than misreporting the mixer's 32-bit float format as the DAC's hardware
/// format.
pub fn prepare_output(
    preferred_device: Option<&str>,
    _source_rate: Option<u32>,
    _exclusive: bool,
    _auto_sample_rate: bool,
) -> (Option<HogGuard>, HalStatus) {
    let _com = ComGuard::new();
    let Some(device) = find_endpoint(preferred_device) else {
        return (None, HalStatus::default());
    };
    let transport = endpoint_transport(&device);
    let hardware_rate = inspect_mix_rate(&device);
    let status = HalStatus {
        device_id: 0,
        exclusive_active: false,
        exclusive_blocked: false,
        integer_mode: false,
        bit_depth: None,
        float_output: false,
        os_processing: false,
        hardware_rate,
        transport,
    };
    (None, status)
}

pub fn settle_output_format(_status: &mut HalStatus) {}

pub fn restore_sample_rates() {}

pub fn is_supported() -> bool {
    true
}
