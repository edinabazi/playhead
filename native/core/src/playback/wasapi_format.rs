//! Format negotiation helpers and bit-exact integer PCM encoders for Windows WASAPI Exclusive.
//!
//! Kept platform-independent so all rate selection and DoP / PCM bit-exactness unit tests run on
//! every OS (including macOS CI).

use crate::dsp::{exact_i16, TpdfDither};

use super::CHANNELS;

/// Integer PCM container layouts negotiated with a Windows DAC in WASAPI Exclusive mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExclusivePcmFormat {
    /// 24 valid bits left-aligned (MSB-justified) in a 32-bit little-endian integer container.
    /// Widely supported by USB Audio 2.0 and HD Audio DAC drivers on Windows.
    I24In32,
    /// Full 32-bit signed little-endian integer PCM.
    I32,
    /// Packed 24-bit signed little-endian integer PCM (3 bytes per sample).
    I24Packed,
    /// 16-bit signed little-endian integer PCM.
    I16,
}

impl ExclusivePcmFormat {
    pub(crate) const fn container_bits(self) -> u16 {
        match self {
            Self::I24In32 | Self::I32 => 32,
            Self::I24Packed => 24,
            Self::I16 => 16,
        }
    }

    pub(crate) const fn valid_bits(self) -> u16 {
        match self {
            Self::I24In32 | Self::I24Packed => 24,
            Self::I32 => 32,
            Self::I16 => 16,
        }
    }

    pub(crate) const fn bytes_per_sample(self) -> usize {
        (self.container_bits() / 8) as usize
    }

    /// Deepest integer formats first; DoP strictly requires 24+ bit integer transport.
    pub(crate) const fn candidates(dop: bool) -> &'static [Self] {
        if dop {
            &[Self::I24In32, Self::I32, Self::I24Packed]
        } else {
            &[Self::I24In32, Self::I32, Self::I24Packed, Self::I16]
        }
    }
}

/// Sample rates to probe in priority order when opening WASAPI Exclusive mode.
///
/// - For DoP: only the exact DoP carrier rate is valid (never resample raw DoP words).
/// - With `auto_sample_rate`: exact source rate, then clean 2× / 4× integer multiples up to
///   768 kHz, then the endpoint's Windows mix rate as a fallback.
/// - Without `auto_sample_rate`: keep the endpoint's Windows mix rate (falling back to common
///   standard rates only if the mix rate is somehow rejected).
pub(crate) fn candidate_rates(
    source_rate: Option<u32>,
    mix_rate: u32,
    auto_sample_rate: bool,
    dop: bool,
) -> Vec<u32> {
    let mut rates = Vec::new();
    let mut push = |rate: u32| {
        if rate > 0 && !rates.contains(&rate) {
            rates.push(rate);
        }
    };
    if dop {
        if let Some(src) = source_rate {
            push(src);
        }
        return rates;
    }
    if auto_sample_rate {
        if let Some(src) = source_rate {
            push(src);
            for mult in [2u32, 4u32] {
                if let Some(candidate) = src.checked_mul(mult) {
                    if candidate <= 768_000 {
                        push(candidate);
                    }
                }
            }
        }
        push(mix_rate);
    } else {
        push(mix_rate);
        push(48_000);
        push(44_100);
    }
    rates
}

/// Converts a normalized `f32` sample to a signed 24-bit integer in `[-8_388_608, 8_388_607]`.
///
/// Every 24-bit integer (and every DoP word encoded by `dop_word_to_f32`) maps bit-for-bit
/// through `f32` because IEEE 754 `f32` has 24 bits of significand precision.
#[inline]
fn sample_to_i24(sample: f32) -> i32 {
    (f64::from(sample) * 8_388_608.0)
        .round()
        .clamp(-8_388_608.0, 8_388_607.0) as i32
}

/// Converts a normalized `f32` sample to a signed 32-bit integer.
///
/// Every 24-bit integer / DoP word `v` encoded as `v / 8_388_608.0` maps exactly to `v << 8`
/// (MSB-justified in the 32-bit word with zero low byte).
#[inline]
fn sample_to_i32(sample: f32) -> i32 {
    (f64::from(sample) * 2_147_483_648.0)
        .round()
        .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

/// Encodes interleaved stereo `f32` frames into a WASAPI Exclusive PCM byte buffer.
pub(crate) fn write_pcm_bytes(
    format: ExclusivePcmFormat,
    out: &mut [u8],
    stereo: &[f32],
    channels: usize,
    mut dither: Option<&mut TpdfDither>,
) {
    let bps = format.bytes_per_sample();
    let frame_bytes = channels * bps;
    debug_assert_eq!(out.len() % frame_bytes, 0);

    for (frame, dst) in out.chunks_exact_mut(frame_bytes).enumerate() {
        let left = stereo[frame * CHANNELS];
        let right = stereo[frame * CHANNELS + 1];
        if channels == 1 {
            let mono = (left + right) * 0.5;
            write_sample(format, &mut dst[..bps], mono, dither.as_deref_mut());
        } else {
            write_sample(format, &mut dst[..bps], left, dither.as_deref_mut());
            write_sample(format, &mut dst[bps..2 * bps], right, dither.as_deref_mut());
            if channels > 2 {
                dst[2 * bps..].fill(0);
            }
        }
    }
}

#[inline]
fn write_sample(
    format: ExclusivePcmFormat,
    dst: &mut [u8],
    sample: f32,
    dither: Option<&mut TpdfDither>,
) {
    match format {
        ExclusivePcmFormat::I24In32 => {
            let shifted = sample_to_i24(sample) << 8;
            dst.copy_from_slice(&shifted.to_le_bytes());
        }
        ExclusivePcmFormat::I32 => {
            let val = sample_to_i32(sample);
            dst.copy_from_slice(&val.to_le_bytes());
        }
        ExclusivePcmFormat::I24Packed => {
            let bytes = sample_to_i24(sample).to_le_bytes();
            dst.copy_from_slice(&bytes[..3]);
        }
        ExclusivePcmFormat::I16 => {
            let val = match dither {
                Some(dither) => dither.quantize_i16(sample),
                None => exact_i16(sample),
            };
            dst.copy_from_slice(&val.to_le_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsd::dop_word_to_f32;

    #[test]
    fn dop_words_round_trip_bit_exact_across_all_24_and_32_bit_layouts() {
        let words: [u32; 6] = [
            0x05_1234,
            0xFA_ABCD,
            0x05_0000,
            0xFA_FFFF,
            0x05_6969,
            0xFA_6969,
        ];
        for pair in words.as_chunks::<2>().0 {
            let stereo = [dop_word_to_f32(pair[0]), dop_word_to_f32(pair[1])];

            // 24-in-32: MSB-justified, low byte zero.
            let mut buf32 = [0u8; 8];
            write_pcm_bytes(ExclusivePcmFormat::I24In32, &mut buf32, &stereo, 2, None);
            assert_eq!(u32::from_le_bytes(buf32[0..4].try_into().unwrap()), pair[0] << 8);
            assert_eq!(u32::from_le_bytes(buf32[4..8].try_into().unwrap()), pair[1] << 8);

            // 32-bit integer: identical top 24 bits, low byte zero.
            let mut buf_i32 = [0u8; 8];
            write_pcm_bytes(ExclusivePcmFormat::I32, &mut buf_i32, &stereo, 2, None);
            assert_eq!(u32::from_le_bytes(buf_i32[0..4].try_into().unwrap()), pair[0] << 8);
            assert_eq!(u32::from_le_bytes(buf_i32[4..8].try_into().unwrap()), pair[1] << 8);

            // 24-bit packed: exact 3 little-endian bytes per sample.
            let mut buf24 = [0u8; 6];
            write_pcm_bytes(ExclusivePcmFormat::I24Packed, &mut buf24, &stereo, 2, None);
            assert_eq!(
                u32::from_le_bytes([buf24[0], buf24[1], buf24[2], 0]),
                pair[0]
            );
            assert_eq!(
                u32::from_le_bytes([buf24[3], buf24[4], buf24[5], 0]),
                pair[1]
            );
        }
    }

    #[test]
    fn full_scale_24_bit_extremes_and_multichannel_padding() {
        let min_24 = -1.0f32;
        let max_24 = 8_388_607.0f32 / 8_388_608.0;
        let stereo = [min_24, max_24];

        let mut buf = [0xFFu8; 16]; // 4 channels × 4 bytes
        write_pcm_bytes(ExclusivePcmFormat::I24In32, &mut buf, &stereo, 4, None);
        assert_eq!(i32::from_le_bytes(buf[0..4].try_into().unwrap()), i32::MIN);
        assert_eq!(
            i32::from_le_bytes(buf[4..8].try_into().unwrap()),
            0x7FFF_FF00
        );
        // Channels 3 & 4 must be zeroed.
        assert_eq!(&buf[8..16], &[0u8; 8]);
    }

    #[test]
    fn candidate_rates_respect_dop_and_auto_sample_rate() {
        // DoP never falls back to another rate.
        assert_eq!(candidate_rates(Some(176_400), 48_000, false, true), vec![176_400]);
        assert_eq!(candidate_rates(Some(352_800), 48_000, true, true), vec![352_800]);
        // Auto sample rate tries exact, 2x, 4x, then mix rate.
        assert_eq!(
            candidate_rates(Some(44_100), 48_000, true, false),
            vec![44_100, 88_200, 176_400, 48_000]
        );
        // High rate caps multiples at 768 kHz.
        assert_eq!(
            candidate_rates(Some(384_000), 48_000, true, false),
            vec![384_000, 768_000, 48_000]
        );
        // Without auto sample rate, stays at mix rate first.
        assert_eq!(
            candidate_rates(Some(96_000), 48_000, false, false),
            vec![48_000, 44_100]
        );
    }

    #[test]
    fn dop_only_probes_24_bit_or_deeper_integer_formats() {
        let dop_formats = ExclusivePcmFormat::candidates(true);
        assert!(!dop_formats.contains(&ExclusivePcmFormat::I16));
        assert!(dop_formats.iter().all(|f| f.valid_bits() >= 24));
    }
}
