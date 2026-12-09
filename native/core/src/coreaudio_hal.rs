//! Hardware Audio Abstraction Layer (HAL) controls for audiophile bit-perfect output:
//! - macOS CoreAudio HAL: automatic hardware DAC sample-rate switching, exclusive "Hog" mode with
//!   RAII Drop cleanup, integer physical format elevation, and sample-rate restoration.
//! - Windows WASAPI: endpoint transport classification (Bluetooth vs wired DAC vs virtual) and
//!   hardware mix-format inspection; exclusive access, sample-rate matching, and DoP run on the
//!   dedicated WASAPI Exclusive stream in `playback::wasapi_exclusive`.
//! - Other platforms compile to clean no-op stubs so cross-platform builds remain effortless.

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

    /// Maps Windows endpoint properties (`DEVPKEY_Device_EnumeratorName` and
    /// `PKEY_AudioEndpoint_FormFactor`) to a [`TransportKind`].
    ///
    /// Bluetooth endpoints stay shared (exclusive mode breaks A2DP / hands-free routing).
    /// Virtual/remote endpoints stay shared. Wired and vendor-driver audio endpoints (USB DACs,
    /// HD Audio, PCIe interfaces, HDMI/DP, S/PDIF, custom XMOS/ASIO-companion drivers) are
    /// classified as `DirectHardware` so WASAPI Exclusive can be attempted on them.
    pub fn from_windows_properties(enumerator: Option<&str>, form_factor: Option<u32>) -> Self {
        // EndpointFormFactor::RemoteNetworkDevice == 0
        if form_factor == Some(0) {
            return Self::Virtual;
        }
        if let Some(raw) = enumerator {
            let upper = raw.trim().to_ascii_uppercase();
            if upper.starts_with("BTH") {
                return Self::Bluetooth;
            }
            if matches!(upper.as_str(), "ROOT" | "MMDEVAPI") {
                return Self::Virtual;
            }
        }
        Self::DirectHardware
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
    /// The CoreAudio device these settings apply to (0 when unknown or not macOS).
    pub device_id: u32,
    pub exclusive_active: bool,
    /// Exclusive mode was asked for but another app already holds the device.
    pub exclusive_blocked: bool,
    /// The DAC is fed integer samples (its physical format), read after the stream opened.
    pub integer_mode: bool,
    /// Bits per sample the DAC is fed, read after the stream opened.
    pub bit_depth: Option<u8>,
    pub float_output: bool,
    /// The OS processes the sound itself (built-in Mac speakers), so it can't be bit-perfect.
    pub os_processing: bool,
    pub hardware_rate: Option<u32>,
    pub transport: TransportKind,
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
pub(crate) mod windows;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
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

    pub fn settle_output_format(_status: &mut HalStatus) {}

    pub fn restore_sample_rates() {}

    pub fn is_supported() -> bool {
        false
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub use fallback::{
    is_supported, prepare_output, restore_sample_rates, settle_output_format, HogGuard,
};
#[cfg(target_os = "macos")]
pub use macos::{
    is_supported, prepare_output, restore_sample_rates, settle_output_format, HogGuard,
};
#[cfg(target_os = "windows")]
pub use windows::{
    is_supported, prepare_output, restore_sample_rates, settle_output_format, HogGuard,
};

/// Whether hardware sample-rate matching requires Exclusive mode on this OS.
///
/// macOS CoreAudio lets Playhead switch a DAC's nominal sample rate even in shared mode.
/// Windows WASAPI locks shared-mode endpoints to the OS mix format, so switching a DAC's
/// sample rate requires WASAPI Exclusive mode.
pub const fn sample_rate_requires_exclusive() -> bool {
    cfg!(target_os = "windows")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_exact_sample_rate_first() {
        let dac = [
            SampleRateRange {
                min: 44_100.0,
                max: 44_100.0,
            },
            SampleRateRange {
                min: 48_000.0,
                max: 48_000.0,
            },
            SampleRateRange {
                min: 88_200.0,
                max: 88_200.0,
            },
            SampleRateRange {
                min: 96_000.0,
                max: 96_000.0,
            },
            SampleRateRange {
                min: 192_000.0,
                max: 192_000.0,
            },
        ];
        assert_eq!(best_matching_rate(44_100, &dac), Some(44_100));
        assert_eq!(best_matching_rate(96_000, &dac), Some(96_000));
        assert_eq!(best_matching_rate(192_000, &dac), Some(192_000));
    }

    #[test]
    fn falls_back_to_lowest_integer_multiple_when_exact_rate_unavailable() {
        let dac_only_high = [
            SampleRateRange {
                min: 88_200.0,
                max: 88_200.0,
            },
            SampleRateRange {
                min: 176_400.0,
                max: 176_400.0,
            },
            SampleRateRange {
                min: 192_000.0,
                max: 192_000.0,
            },
        ];
        assert_eq!(best_matching_rate(44_100, &dac_only_high), Some(88_200));
        assert_eq!(best_matching_rate(96_000, &dac_only_high), Some(192_000));
        assert_eq!(best_matching_rate(32_000, &dac_only_high), None);
    }

    #[test]
    fn handles_continuous_sample_rate_range() {
        let continuous = [SampleRateRange {
            min: 44_100.0,
            max: 384_000.0,
        }];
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

    #[test]
    fn windows_transport_classification_protects_bluetooth_and_virtual() {
        assert_eq!(
            TransportKind::from_windows_properties(Some("USB"), Some(3)),
            TransportKind::DirectHardware
        );
        assert_eq!(
            TransportKind::from_windows_properties(Some("HDAUDIO"), Some(1)),
            TransportKind::DirectHardware
        );
        assert_eq!(
            TransportKind::from_windows_properties(Some("BTHENUM"), Some(3)),
            TransportKind::Bluetooth
        );
        assert_eq!(
            TransportKind::from_windows_properties(Some("BTHHFENUM"), Some(5)),
            TransportKind::Bluetooth
        );
        assert_eq!(
            TransportKind::from_windows_properties(Some("BTHLE"), Some(3)),
            TransportKind::Bluetooth
        );
        assert_eq!(
            TransportKind::from_windows_properties(Some("ROOT"), Some(1)),
            TransportKind::Virtual
        );
        assert_eq!(
            TransportKind::from_windows_properties(Some("USB"), Some(0)),
            TransportKind::Virtual
        );
    }
}
