//! DSD over PCM output: a DSD file's 1-bit stream reaches a DoP-capable DAC untouched, carried in
//! 24-bit PCM words.
//!
//! DoP only goes out when nothing between the decoder and the DAC can change a bit: exclusive
//! access, the exact DoP rate, an integer DAC format of at least 24 bits, no OS processing and
//! normal speed. The callback then skips volume, EQ and fades, and stamps the alternating DoP
//! markers itself, so they stay unbroken across seeks, gaps, pauses and track changes, and
//! anything that isn't the file's audio goes out as DSD silence that keeps the DAC locked.

use cpal::SampleFormat;

use super::{AudioFile, AudiophileConfig, Engine, Output, Result, CHANNELS};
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
        for (index, frame) in block.as_chunks_mut::<CHANNELS>().0.iter_mut().enumerate() {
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

    /// Whether an active output already failed DoP for `dop_rate` (or cannot carry DoP at all).
    pub(super) fn dop_already_failed_on(
        hal: &HalStatus,
        dop_failed_rate: Option<u32>,
        dop_rate: u32,
    ) -> bool {
        let device_cannot_carry_dop =
            !hal.exclusive_active || hal.os_processing || !hal.transport.supports_direct_hal();
        dop_failed_rate == Some(dop_rate) || (dop_failed_rate.is_some() && device_cannot_carry_dop)
    }

    /// Whether an existing output must be reopened for a newly loaded track.
    /// DoP always requires the DAC to match the track's exact DoP carrier rate even when
    /// `auto_sample_rate` is off, so raw DoP words are never resampled.
    pub(super) fn needs_output_reopen(
        out_dop: bool,
        out_rate: u32,
        out_direct_hal: bool,
        want_dop: bool,
        desired_rate: u32,
        auto_sample_rate: bool,
    ) -> bool {
        out_dop != want_dop
            || (want_dop && out_rate != desired_rate)
            || (auto_sample_rate && out_direct_hal && out_rate != desired_rate)
    }

    /// Whether `file` should play as DoP on the current output: it wants DoP, unless this output
    /// already tried DoP at the file's rate (or can't carry it at all) and fell back to PCM. That
    /// keeps a DSD album gapless in PCM instead of retrying DoP for every track.
    pub(super) fn dop_for_output(&self, file: &AudioFile) -> bool {
        self.wants_dop(file)
            && !self.output.as_ref().is_some_and(|out| {
                !out.dop
                    && file
                        .dop_sample_rate()
                        .is_some_and(|rate| out.dop_already_failed(rate))
            })
    }

    /// The output is in a different mode (DoP or PCM) from the one the current track wants.
    pub(super) fn dop_mode_changed(&self) -> bool {
        let Some(track) = self.track.as_ref() else {
            return false;
        };
        let wanted = self.dop_for_output(&track.file);
        self.output
            .as_ref()
            .map_or(wanted, |output| wanted != output.dop)
    }

    /// Opens the output for the current track, as DoP when it wants it and the device carries
    /// it untouched, and otherwise as PCM (switching the track's decoder to match).
    pub(super) fn open_output_for_track(&mut self) -> Result<Output> {
        let wanted = self
            .track
            .as_ref()
            .is_some_and(|track| self.wants_dop(&track.file));
        let dop_rate = self
            .track
            .as_ref()
            .and_then(|track| track.file.dop_sample_rate());
        if let Some(track) = self.track.as_mut() {
            track.file.set_dop(wanted);
        }
        let mut failed_dop_rate = None;
        if wanted {
            match self.build_output(true) {
                Ok(output) => return Ok(output),
                Err(error) => eprintln!("DoP output unavailable, playing DSD as PCM: {error}"),
            }
            failed_dop_rate = dop_rate;
            // A failed DoP attempt may have re-clocked the DAC to the DoP rate; restore it if
            // the user hasn't asked for automatic sample-rate switching.
            if !self.audiophile.auto_sample_rate {
                coreaudio_hal::restore_sample_rates();
            }
            if let Some(track) = self.track.as_mut() {
                track.file.set_dop(false);
            }
        }
        let mut output = self.build_output(false)?;
        output.dop_failed_rate = failed_dop_rate;
        Ok(output)
    }

    /// Some devices take exclusive access and then refuse to open a stream on it (the MacBook's
    /// own speakers answer `!obj`). Playing shared beats not playing, so a refused exclusive open
    /// is tried again without it; the signal path then shows the output as shared.
    /// DoP always requires exclusive access, so a failed DoP exclusive open does not retry shared
    /// (the caller falls back to PCM instead).
    fn build_output(&self, dop: bool) -> Result<Output> {
        match self.build_output_with(dop, self.audiophile) {
            Err(error) if self.audiophile.exclusive_mode && !dop => {
                eprintln!("Exclusive output refused, playing shared: {error}");
                let shared = AudiophileConfig { exclusive_mode: false, ..self.audiophile };
                self.build_output_with(dop, shared)
            }
            built => built,
        }
    }

    fn build_output_with(&self, dop: bool, audiophile: AudiophileConfig) -> Result<Output> {
        let source_rate = self.track.as_ref().map(|track| track.file.sample_rate);
        Output::build(
            &self.shared,
            &self.host,
            self.preferred_output_device.as_deref(),
            source_rate,
            audiophile,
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

    #[test]
    fn switching_dop_rates_always_reopens_even_with_auto_rate_off() {
        // DSD64 (176.4 kHz DoP) -> DSD128 (352.8 kHz DoP) must reopen so DoP is never resampled.
        assert!(Engine::needs_output_reopen(
            true, 176_400, true, true, 352_800, false
        ));
        assert!(!Engine::needs_output_reopen(
            true, 176_400, true, true, 176_400, false
        ));
        // PCM with auto_sample_rate off stays open at its current rate.
        assert!(!Engine::needs_output_reopen(
            false, 48_000, true, false, 96_000, false
        ));
    }

    #[test]
    fn dop_failure_suppresses_retries_for_same_rate_or_non_dop_devices() {
        let direct_dac = HalStatus {
            exclusive_active: true,
            transport: coreaudio_hal::TransportKind::DirectHardware,
            ..HalStatus::default()
        };
        // DAC failed 352.8 kHz (DSD128), so don't retry 352.8 kHz, but DO try 176.4 kHz (DSD64).
        assert!(Engine::dop_already_failed_on(
            &direct_dac,
            Some(352_800),
            352_800
        ));
        assert!(!Engine::dop_already_failed_on(
            &direct_dac,
            Some(352_800),
            176_400
        ));
        // Built-in speakers (os_processing) can never carry DoP at any rate.
        let speakers = HalStatus {
            os_processing: true,
            ..direct_dac
        };
        assert!(Engine::dop_already_failed_on(
            &speakers,
            Some(352_800),
            176_400
        ));
    }
}
