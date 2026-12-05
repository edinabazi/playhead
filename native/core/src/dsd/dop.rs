//! DoP v1.1 (DSD over PCM): 1-bit audio carried untouched in 24-bit PCM words so a DoP-capable
//! DAC can play it natively over an ordinary PCM link.
//!
//! Each 24-bit word is `[marker, first byte, second byte]`: a marker (0x05 and 0xFA alternating
//! frame by frame, the same on every channel of a frame) followed by 16 consecutive DSD bits of
//! that channel, earliest bit first. The PCM rate is the DSD rate / 16 (DSD64 → 176.4 kHz,
//! DSD128 → 352.8 kHz, DSD256 → 705.6 kHz).
//!
//! Words are handed out as `f32` equal to the word read as a signed 24-bit integer divided by
//! 2^23, which every 24-bit integer survives exactly, so an output stage that converts with
//! `(sample * 8_388_608.0) as i32` (no dither, no gain, no resampling) recovers the word bit for
//! bit.

/// Marker byte of even DoP frames.
pub const DOP_MARKER_FIRST: u8 = 0x05;
/// Marker byte of odd DoP frames.
pub const DOP_MARKER_SECOND: u8 = 0xFA;

/// Packs a DoP word into the low 24 bits of a `u32`: `marker << 16 | first << 8 | second`.
pub fn dop_word(marker: u8, first: u8, second: u8) -> u32 {
    (u32::from(marker) << 16) | (u32::from(first) << 8) | u32::from(second)
}

/// The `f32` sample carrying a 24-bit DoP word (signed 24-bit value / 2^23).
pub fn dop_word_to_f32(word: u32) -> f32 {
    // Sign-extend bit 23 by shifting it into the i32 sign bit and back.
    let signed = ((word << 8) as i32) >> 8;
    signed as f32 / 8_388_608.0
}

/// Inverse of [`dop_word_to_f32`]: the 24-bit word an output stage would send for `sample`.
pub fn f32_to_dop_word(sample: f32) -> u32 {
    ((sample * 8_388_608.0) as i32 as u32) & 0x00FF_FFFF
}

/// Alternating marker state. It deliberately survives seeks: a DAC fed one continuous stream
/// must never see the same marker twice in a row, whatever the decoder did in between.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct MarkerSequence {
    second_next: bool,
}

impl MarkerSequence {
    /// The marker for the next frame, advancing the sequence.
    #[inline]
    pub(super) fn next(&mut self) -> u8 {
        let marker = if self.second_next {
            DOP_MARKER_SECOND
        } else {
            DOP_MARKER_FIRST
        };
        self.second_next = !self.second_next;
        marker
    }

    pub(super) fn reset(&mut self) {
        self.second_next = false;
    }
}
