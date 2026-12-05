//! Bauer stereophonic-to-binaural (BS2B) headphone crossfeed, following libbs2b's design.
//!
//! Each ear gets its own channel through a gentle high boost plus the other channel through a
//! first-order low-pass at `fcut`, `feed` dB down. The default (700 Hz, 4.5 dB) is libbs2b's
//! "default" preset. Output is scaled so a mono signal keeps unity gain at DC.

use std::f64::consts::PI;

#[derive(Clone, Copy, Debug)]
pub struct CrossfeedProcessor {
    a0_lo: f64,
    b1_lo: f64,
    a0_hi: f64,
    a1_hi: f64,
    b1_hi: f64,
    gain: f64,
    lo_l: f64,
    lo_r: f64,
    hi_l: f64,
    hi_r: f64,
    prev_l: f64,
    prev_r: f64,
}

impl CrossfeedProcessor {
    /// libbs2b's default preset: 700 Hz cut, 4.5 dB feed.
    pub fn new(sample_rate: f64) -> Self {
        Self::with_params(sample_rate, 700.0, 4.5)
    }

    /// `fcut_hz` is the low-pass cut (libbs2b allows 300–2000 Hz), `feed_db` how far below the
    /// direct signal the crossfed bass sits (1–15 dB).
    pub fn with_params(sample_rate: f64, fcut_hz: f64, feed_db: f64) -> Self {
        let sample_rate = sample_rate.max(8_000.0);
        let fc_lo = fcut_hz.clamp(300.0, 2000.0);
        let level = feed_db.clamp(1.0, 15.0);

        // libbs2b init(): gains in dB, then as multipliers.
        let gb_lo = level * -5.0 / 6.0 - 3.0;
        let gb_hi = level / 6.0 - 3.0;
        let g_lo = 10f64.powf(gb_lo / 20.0);
        let g_hi = 1.0 - 10f64.powf(gb_hi / 20.0);
        let fc_hi = fc_lo * 2f64.powf((gb_lo - 20.0 * g_hi.log10()) / 12.0);

        let x = (-2.0 * PI * fc_lo / sample_rate).exp();
        let (b1_lo, a0_lo) = (x, g_lo * (1.0 - x));
        let x = (-2.0 * PI * fc_hi / sample_rate).exp();
        let (b1_hi, a0_hi, a1_hi) = (x, 1.0 - g_hi * (1.0 - x), -x);

        Self {
            a0_lo,
            b1_lo,
            a0_hi,
            a1_hi,
            b1_hi,
            gain: 1.0 / (1.0 - g_hi + g_lo),
            lo_l: 0.0,
            lo_r: 0.0,
            hi_l: 0.0,
            hi_r: 0.0,
            prev_l: 0.0,
            prev_r: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.lo_l = 0.0;
        self.lo_r = 0.0;
        self.hi_l = 0.0;
        self.hi_r = 0.0;
        self.prev_l = 0.0;
        self.prev_r = 0.0;
    }

    #[inline]
    pub fn process_stereo(&mut self, left: f64, right: f64) -> (f64, f64) {
        let hi_l = self.a0_hi * left + self.a1_hi * self.prev_l + self.b1_hi * self.hi_l;
        let hi_r = self.a0_hi * right + self.a1_hi * self.prev_r + self.b1_hi * self.hi_r;
        self.prev_l = left;
        self.prev_r = right;
        self.hi_l = if hi_l.abs() < 1e-30 { 0.0 } else { hi_l };
        self.hi_r = if hi_r.abs() < 1e-30 { 0.0 } else { hi_r };

        let lo_l = self.a0_lo * left + self.b1_lo * self.lo_l;
        let lo_r = self.a0_lo * right + self.b1_lo * self.lo_r;
        self.lo_l = if lo_l.abs() < 1e-30 { 0.0 } else { lo_l };
        self.lo_r = if lo_r.abs() < 1e-30 { 0.0 } else { lo_r };

        (
            (self.hi_l + self.lo_r) * self.gain,
            (self.hi_r + self.lo_l) * self.gain,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(cf: &mut CrossfeedProcessor, left: f64, right: f64) -> (f64, f64) {
        let mut out = (0.0, 0.0);
        for _ in 0..20_000 {
            out = cf.process_stereo(left, right);
        }
        out
    }

    #[test]
    fn mono_keeps_unity_gain_at_dc() {
        let out = settle(&mut CrossfeedProcessor::new(48_000.0), 0.5, 0.5);
        assert!(
            (out.0 - 0.5).abs() < 1e-6 && (out.1 - 0.5).abs() < 1e-6,
            "{out:?}"
        );
    }

    #[test]
    fn hard_panned_bass_crosses_over_at_the_feed_level() {
        // At DC the crossfed side sits `feed` dB under the direct side: 4.5 dB by default.
        let (direct, cross) = settle(&mut CrossfeedProcessor::new(48_000.0), 1.0, 0.0);
        let feed_db = 20.0 * (direct / cross).log10();
        assert!((feed_db - 4.5).abs() < 0.05, "feed {feed_db} dB");
    }

    #[test]
    fn matches_libbs2b_coefficients() {
        // libbs2b with fcut 700 Hz, feed 4.5 dB at 44.1 kHz.
        let cf = CrossfeedProcessor::new(44_100.0);
        assert!((cf.b1_lo - 0.905_079).abs() < 1e-5, "b1_lo {}", cf.b1_lo);
        assert!((cf.gain - 0.812_006).abs() < 1e-4, "gain {}", cf.gain);
    }
}
