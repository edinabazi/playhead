//! What the Signal Path popover reports: every step between the file and the DAC, and an
//! honest verdict on whether the DAC receives the file's samples unchanged.

use crate::coreaudio_hal::TransportKind;
use crate::resample::ResamplerQuality;

/// Overall signal chain purity classification (shown in the Signal Path popover).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalQuality {
    /// The DAC receives the file's samples unchanged: exclusive access, no OS processing, the
    /// file's own rate, a format at least as deep as the file, and nothing in the chain.
    BitPerfect,
    /// Nothing in Playhead changes the samples, but the OS mixer, a shallower format, volume,
    /// a downmix or a crossfade may.
    Lossless,
    /// Active EQ, crossfeed, loudness normalization, speed change, DSD→PCM, or sample-rate conversion.
    Enhanced,
}

/// Snapshot of the live audio signal path from source file to output hardware.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SignalPath {
    pub source_sample_rate: u32,
    pub source_bit_depth: Option<u8>,
    pub source_channels: usize,
    pub is_dsd: bool,
    pub dsd_rate_label: Option<String>,
    pub memory_buffered: bool,
    pub resampler_active: bool,
    pub resampler_quality: ResamplerQuality,
    pub dsp_active: bool,
    pub eq_bands_active: usize,
    pub crossfeed_active: bool,
    pub volume_attenuated: bool,
    pub rate_changed: bool,
    /// A crossfade into the next track is mixing two tracks right now.
    pub crossfade_active: bool,
    pub output_device: String,
    pub output_sample_rate: u32,
    pub output_transport: TransportKind,
    pub exclusive_mode: bool,
    /// Exclusive mode was asked for but another app holds the device.
    pub exclusive_blocked: bool,
    pub integer_mode: bool,
    /// DSD reaches the DAC as DoP, bit for bit.
    pub dop_active: bool,
    /// Bits per sample the DAC is fed at, when CoreAudio reports it.
    pub output_bit_depth: Option<u8>,
    pub float_output: bool,
    /// The OS processes the output before the drivers (built-in Mac speakers).
    pub os_processing: bool,
}

impl SignalPath {
    pub fn quality(&self, normalization_active: bool) -> SignalQuality {
        // DoP only goes out when the DAC is fed the DSD bits untouched.
        if self.dop_active {
            return SignalQuality::BitPerfect;
        }
        let altered = self.is_dsd
            || self.resampler_active
            || self.dsp_active
            || self.rate_changed
            || normalization_active
            || (self.source_sample_rate > 0
                && self.output_sample_rate > 0
                && self.source_sample_rate != self.output_sample_rate);
        if altered {
            return SignalQuality::Enhanced;
        }
        if self.bit_perfect_output() {
            SignalQuality::BitPerfect
        } else {
            SignalQuality::Lossless
        }
    }

    /// The output side carries the samples through unchanged. Unknown depths count as not.
    fn bit_perfect_output(&self) -> bool {
        let deep_enough = match (self.output_bit_depth, self.source_bit_depth) {
            (Some(out), Some(source)) => out >= source && !(self.float_output && source > 24),
            _ => false,
        };
        self.exclusive_mode
            && !self.os_processing
            && !self.volume_attenuated
            && !self.crossfade_active
            && self.source_channels <= 2
            && deep_enough
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exclusive_24_bit() -> SignalPath {
        SignalPath {
            source_sample_rate: 96_000,
            source_bit_depth: Some(24),
            source_channels: 2,
            output_sample_rate: 96_000,
            exclusive_mode: true,
            integer_mode: true,
            output_bit_depth: Some(24),
            ..SignalPath::default()
        }
    }

    #[test]
    fn exclusive_matching_untouched_output_is_bit_perfect() {
        assert_eq!(exclusive_24_bit().quality(false), SignalQuality::BitPerfect);
    }

    #[test]
    fn processing_makes_it_enhanced() {
        let path = SignalPath {
            dsp_active: true,
            ..exclusive_24_bit()
        };
        assert_eq!(path.quality(false), SignalQuality::Enhanced);
        assert_eq!(exclusive_24_bit().quality(true), SignalQuality::Enhanced);
        let resampled = SignalPath {
            output_sample_rate: 48_000,
            ..exclusive_24_bit()
        };
        assert_eq!(resampled.quality(false), SignalQuality::Enhanced);
    }

    #[test]
    fn anything_the_output_might_change_is_only_lossless() {
        let cases = [
            SignalPath {
                exclusive_mode: false,
                ..exclusive_24_bit()
            },
            SignalPath {
                os_processing: true,
                ..exclusive_24_bit()
            },
            SignalPath {
                volume_attenuated: true,
                ..exclusive_24_bit()
            },
            SignalPath {
                crossfade_active: true,
                ..exclusive_24_bit()
            },
            SignalPath {
                source_channels: 6,
                ..exclusive_24_bit()
            },
            SignalPath {
                output_bit_depth: Some(16),
                ..exclusive_24_bit()
            },
            SignalPath {
                output_bit_depth: None,
                ..exclusive_24_bit()
            },
            SignalPath {
                source_bit_depth: None,
                ..exclusive_24_bit()
            },
        ];
        for path in cases {
            assert_eq!(path.quality(false), SignalQuality::Lossless, "{path:?}");
        }
    }

    #[test]
    fn float32_output_carries_24_bit_but_not_32_bit_integer() {
        let float = SignalPath {
            output_bit_depth: Some(32),
            float_output: true,
            integer_mode: false,
            ..exclusive_24_bit()
        };
        assert_eq!(float.quality(false), SignalQuality::BitPerfect);
        let deep = SignalPath {
            source_bit_depth: Some(32),
            ..float
        };
        assert_eq!(deep.quality(false), SignalQuality::Lossless);
    }
}
