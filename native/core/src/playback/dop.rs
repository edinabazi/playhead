//! DSD over PCM output: a DSD file's 1-bit stream reaches a DoP-capable DAC untouched, carried in
//! 24-bit PCM words.
//!
//! DoP only goes out when nothing between the decoder and the DAC can change a bit: exclusive
//! access, the exact DoP rate, an integer DAC format of at least 24 bits, no OS processing and
//! normal speed. The callback then skips volume, EQ and fades, and stamps the alternating DoP
//! markers itself, so they stay unbroken across seeks, gaps, pauses and track changes, and
//! anything that isn't the file's audio goes out as DSD silence that keeps the DAC locked.

use cpal::SampleFormat;

use super::{AudioFile, Engine, Output, Result, CHANNELS};
use crate::coreaudio_hal::{self, HalStatus};
use crate::dsd::{dop_word_to_f32, f32_to_dop_word, DOP_MARKER_FIRST, DOP_MARKER_SECOND};

/// The DSD idle pattern (alternating bits), which DACs play as silence.
const DSD_SILENCE: u32 = 0x6969;

/// The callback's marker sequence.
#[derive(Default)]
pub(super) struct DopStamp {
    second_next: bool,
}

impl DopStamp {
    /// Re-stamps every frame of `block` with the next marker. The first `live_frames` keep their
    /// DSD bits; the rest become DSD silence.
    pub(super) fn stamp(&mut self, block: &mut [f32], live_frames: usize) {
        for (index, frame) in block.chunks_exact_mut(CHANNELS).enumerate() {
            let marker = if self.second_next {
                DOP_MARKER_SECOND
            } else {
                DOP_MARKER_FIRST
            };
            self.second_next = !self.second_next;
            for sample in frame {
                let bits = if index < live_frames {
                    f32_to_dop_word(*sample) & 0xFFFF
                } else {
                    DSD_SILENCE
                };
                *sample = dop_word_to_f32((u32::from(marker) << 16) | bits);
            }
        }
    }
}

/// Whether a stream in this format hands 24-bit words to CoreAudio exactly: float and 24/32-bit
/// integer samples hold them, 16- and 8-bit ones don't, and a mono stream would mix the channels.
pub(super) fn format_carries_dop(format: SampleFormat, channels: usize) -> bool {
    channels >= 2
        && matches!(
            format,
            SampleFormat::F32 | SampleFormat::F64 | SampleFormat::I32 | SampleFormat::I24
        )
}

/// Whether an opened output feeds the DAC DoP words untouched.
pub(super) fn output_carries_dop(hal: &HalStatus, stream_rate: u32, dop_rate: u32) -> bool {
    hal.exclusive_active
        && !hal.os_processing
        && !hal.float_output
        && hal.bit_depth.is_some_and(|bits| bits >= 24)
        && stream_rate == dop_rate
}

impl Engine {
    /// Whether `file` should play as DoP with the current settings, if the device can take it.
    pub(super) fn wants_dop(&self, file: &AudioFile) -> bool {
        self.audiophile.dop
            && self.audiophile.exclusive_mode
            && coreaudio_hal::is_supported()
            && (self.rate - 1.0).abs() < 1e-6
            && file.channels <= 2
            && file.dop_sample_rate().is_some()
    }

    /// The output is in a different mode (DoP or PCM) from the one the current track wants.
    pub(super) fn dop_mode_changed(&self) -> bool {
        let wanted = self
            .track
            .as_ref()
            .is_some_and(|track| self.wants_dop(&track.file));
        let current = self.output.as_ref().is_some_and(|output| output.dop);
        self.track.is_some() && wanted != current
    }

    /// Opens the output for the current track, as DoP when it wants it and the device carries
    /// it untouched, and otherwise as PCM (switching the track's decoder to match).
    pub(super) fn open_output_for_track(&mut self) -> Result<Output> {
        let wanted = self
            .track
            .as_ref()
            .is_some_and(|track| self.wants_dop(&track.file));
        if let Some(track) = self.track.as_mut() {
            track.file.set_dop(wanted);
        }
        if wanted {
            match self.build_output(true) {
                Ok(output) => return Ok(output),
                Err(error) => eprintln!("DoP output unavailable, playing DSD as PCM: {error}"),
            }
            if let Some(track) = self.track.as_mut() {
                track.file.set_dop(false);
            }
        }
        self.build_output(false)
    }

    fn build_output(&self, dop: bool) -> Result<Output> {
        let source_rate = self.track.as_ref().map(|track| track.file.sample_rate);
        Output::build(
            &self.shared,
            &self.host,
            self.preferred_output_device.as_deref(),
            source_rate,
            self.audiophile,
            dop,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamping_keeps_the_dsd_bits_and_alternates_markers_across_blocks() {
        let word = |marker: u32, bits: u32| dop_word_to_f32((marker << 16) | bits);
        // A decoder's words with a repeated marker (as after a seek) and its own DSD bits.
        let mut block = vec![
            word(0x05, 0x1234),
            word(0x05, 0xABCD),
            word(0x05, 0x0F0F),
            word(0x05, 0xF0F0),
        ];
        let mut stamp = DopStamp::default();
        stamp.stamp(&mut block, 2);
        let words: Vec<u32> = block
            .iter()
            .map(|sample| f32_to_dop_word(*sample))
            .collect();
        assert_eq!(words, [0x05_1234, 0x05_ABCD, 0xFA_0F0F, 0xFA_F0F0]);

        // The next block carries on with the other marker; frames past the audio are silence.
        let mut next = vec![word(0x05, 0x1111), word(0x05, 0x2222), 0.0, 0.0];
        stamp.stamp(&mut next, 1);
        let words: Vec<u32> = next.iter().map(|sample| f32_to_dop_word(*sample)).collect();
        assert_eq!(words, [0x05_1111, 0x05_2222, 0xFA_6969, 0xFA_6969]);
    }

    #[test]
    fn only_untouched_integer_outputs_at_the_dop_rate_carry_dop() {
        let hal = HalStatus {
            exclusive_active: true,
            bit_depth: Some(24),
            integer_mode: true,
            ..HalStatus::default()
        };
        assert!(output_carries_dop(&hal, 176_400, 176_400));
        assert!(!output_carries_dop(&hal, 88_200, 176_400));
        assert!(!output_carries_dop(
            &HalStatus {
                exclusive_active: false,
                ..hal.clone()
            },
            176_400,
            176_400
        ));
        assert!(!output_carries_dop(
            &HalStatus {
                bit_depth: Some(16),
                ..hal.clone()
            },
            176_400,
            176_400
        ));
        assert!(!output_carries_dop(
            &HalStatus {
                float_output: true,
                bit_depth: Some(32),
                ..hal
            },
            176_400,
            176_400
        ));
        assert!(format_carries_dop(SampleFormat::F32, 2));
        assert!(!format_carries_dop(SampleFormat::I16, 2));
        assert!(!format_carries_dop(SampleFormat::F32, 1));
    }
}
