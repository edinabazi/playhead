//! The DSD→PCM decimation filter: one linear-phase Kaiser-windowed sinc low-pass applied at the
//! 1-bit rate and evaluated only at the output instants, through per-byte lookup tables.
//!
//! The filter is specified relative to the PCM output rate (88.2 kHz for the 44.1 kHz family), so
//! every DSD rate gets the same response in hertz: flat to 20 kHz, and at least 100 dB down from
//! 66 kHz, below the 68.2 kHz point where content starts folding back into 0–20 kHz. Its length is
//! `TAPS_PER_DECIMATION` × the decimation factor, i.e. 16 output samples' worth of 1-bit history
//! (512 taps at DSD64, 2048 at DSD256).
//!
//! Each tap pair sees a ±1 bit, so eight taps collapse into a 256-entry table indexed by one DSD
//! byte: an output sample costs one table read and add per input byte instead of eight multiplies.

use std::f64::consts::PI;
use std::sync::OnceLock;

/// Filter length per unit of decimation (taps = 16 × decimation, a whole number of bytes).
pub(super) const TAPS_PER_DECIMATION: usize = 16;
/// Upper edge of the flat passband, as a fraction of the PCM output rate (20 kHz at 88.2 kHz).
pub(super) const PASSBAND_EDGE: f64 = 20_000.0 / 88_200.0;
/// Lower edge of the ≥100 dB stopband, as a fraction of the PCM output rate (66 kHz at 88.2 kHz).
pub(super) const STOPBAND_EDGE: f64 = 66_000.0 / 88_200.0;

/// Designs the decimation filter taps for `decimation` (DSD rate / PCM rate), normalised to unity
/// DC gain: an all-ones bitstream (100% modulation) decodes to +1.0. SACD's 0 dB reference is 50%
/// modulation, so it lands at −6 dBFS and the modulator's permitted overshoot above it does not
/// clip. That is the usual SACD-to-PCM level convention.
pub(super) fn design_taps(decimation: usize) -> Vec<f64> {
    let len = TAPS_PER_DECIMATION * decimation;
    let d = decimation as f64;
    // Cutoff (−6 dB point) halfway through the transition band, in cycles per 1-bit sample.
    let cutoff = (PASSBAND_EDGE + STOPBAND_EDGE) * 0.5 / d;
    let transition = (STOPBAND_EDGE - PASSBAND_EDGE) / d;
    // Kaiser's estimate of the attenuation this length reaches over this transition width.
    let attenuation = 2.285 * (len - 1) as f64 * 2.0 * PI * transition + 7.95;
    let beta = 0.1102 * (attenuation - 8.7);
    let mid = (len - 1) as f64 * 0.5;
    let i0_beta = bessel_i0(beta);
    let mut taps: Vec<f64> = (0..len)
        .map(|n| {
            let x = n as f64 - mid;
            let sinc = if x == 0.0 {
                2.0 * cutoff
            } else {
                (2.0 * PI * cutoff * x).sin() / (PI * x)
            };
            let r = x / mid;
            let window = bessel_i0(beta * (1.0 - r * r).max(0.0).sqrt()) / i0_beta;
            sinc * window
        })
        .collect();
    let sum: f64 = taps.iter().sum();
    for tap in &mut taps {
        *tap /= sum;
    }
    taps
}

/// Zeroth-order modified Bessel function of the first kind (power series; converges for β ≤ 30).
fn bessel_i0(x: f64) -> f64 {
    let half_sq = x * x * 0.25;
    let mut term = 1.0;
    let mut sum = 1.0;
    for k in 1..200 {
        term *= half_sq / (k * k) as f64;
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

/// Magnitude response in dB of `taps` at `freq`, given as a fraction of the 1-bit sample rate.
#[cfg(test)]
pub(super) fn response_db(taps: &[f64], freq: f64) -> f64 {
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (n, &tap) in taps.iter().enumerate() {
        let phase = -2.0 * PI * freq * n as f64;
        re += tap * phase.cos();
        im += tap * phase.sin();
    }
    20.0 * (re * re + im * im).sqrt().max(1e-300).log10()
}

/// Byte-indexed lookup tables for one decimation factor. `rows[i][v]` is the contribution of DSD
/// byte value `v` (MSB = earliest bit) at byte position `i` of the filter window.
pub(super) struct DecimationLut {
    rows: Vec<[f32; 256]>,
}

impl DecimationLut {
    fn build(decimation: usize) -> Self {
        let taps = design_taps(decimation);
        let rows = taps
            .as_chunks::<8>()
            .0
            .iter()
            .map(|byte_taps| {
                let mut row = [0.0f32; 256];
                for (value, slot) in row.iter_mut().enumerate() {
                    let mut acc = 0.0f64;
                    for (bit, &tap) in byte_taps.iter().enumerate() {
                        let one = (value >> (7 - bit)) & 1 == 1;
                        acc += if one { tap } else { -tap };
                    }
                    *slot = acc as f32;
                }
                row
            })
            .collect();
        Self { rows }
    }

    /// Number of DSD bytes (per channel) one output sample looks at.
    pub(super) fn window_bytes(&self) -> usize {
        self.rows.len()
    }

    /// Filters one window of `window_bytes()` MSB-first DSD bytes into a PCM sample.
    #[inline]
    pub(super) fn filter(&self, window: &[u8]) -> f32 {
        debug_assert_eq!(window.len(), self.rows.len());
        let mut acc = [0.0f32; 4];
        let rows = self
            .rows
            .as_chunks::<4>()
            .0
            .iter()
            .zip(window.as_chunks::<4>().0);
        for (row4, bytes4) in rows {
            acc[0] += row4[0][bytes4[0] as usize];
            acc[1] += row4[1][bytes4[1] as usize];
            acc[2] += row4[2][bytes4[2] as usize];
            acc[3] += row4[3][bytes4[3] as usize];
        }
        (acc[0] + acc[1]) + (acc[2] + acc[3])
    }
}

/// The shared lookup tables for `decimation` (32, 64, 128, 256 or 512), built on first use.
pub(super) fn lut(decimation: usize) -> &'static DecimationLut {
    static TABLES: [OnceLock<DecimationLut>; 5] = [
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
        OnceLock::new(),
    ];
    let slot = (decimation / 32).trailing_zeros().min(4) as usize;
    TABLES[slot].get_or_init(|| DecimationLut::build(32 << slot))
}
