//! Filters and dynamics shared by analysis and playback. Filter formulas follow the Web Audio
//! specification (as implemented in Chromium) so results match the Electron renderer's graph.

use std::f64::consts::PI;

use serde::{Deserialize, Serialize};

/// Filter topology for one parametric EQ band (matches EqualizerAPO / AutoEQ filter types).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FilterType {
    #[default]
    Peaking,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

impl FilterType {
    pub const ALL: [Self; 5] = [
        Self::Peaking,
        Self::LowShelf,
        Self::HighShelf,
        Self::LowPass,
        Self::HighPass,
    ];

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Peaking => "PK",
            Self::LowShelf => "LS",
            Self::HighShelf => "HS",
            Self::LowPass => "LP",
            Self::HighPass => "HP",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Peaking => "Peak",
            Self::LowShelf => "Low Shelf",
            Self::HighShelf => "High Shelf",
            Self::LowPass => "Low Pass",
            Self::HighPass => "High Pass",
        }
    }

    pub fn uses_gain(self) -> bool {
        matches!(self, Self::Peaking | Self::LowShelf | Self::HighShelf)
    }
}

/// One parametric EQ band: topology, center/corner frequency (Hz), gain (dB), and Q factor.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParametricBand {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub filter_type: FilterType,
    pub frequency: f64,
    pub gain_db: f64,
    pub q: f64,
}

fn default_true() -> bool {
    true
}

impl ParametricBand {
    pub fn peaking(frequency: f64, gain_db: f64, q: f64) -> Self {
        Self {
            enabled: true,
            filter_type: FilterType::Peaking,
            frequency,
            gain_db,
            q,
        }
    }

    pub fn low_shelf(frequency: f64, gain_db: f64, q: f64) -> Self {
        Self {
            enabled: true,
            filter_type: FilterType::LowShelf,
            frequency,
            gain_db,
            q,
        }
    }

    pub fn high_shelf(frequency: f64, gain_db: f64, q: f64) -> Self {
        Self {
            enabled: true,
            filter_type: FilterType::HighShelf,
            frequency,
            gain_db,
            q,
        }
    }

    /// True when this band alters the signal (enabled and non-unity).
    pub fn is_active(&self) -> bool {
        if !self.enabled {
            return false;
        }
        match self.filter_type {
            FilterType::Peaking | FilterType::LowShelf | FilterType::HighShelf => {
                self.gain_db.abs() > 1e-4
            }
            FilterType::LowPass | FilterType::HighPass => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BiquadCoefficients {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl BiquadCoefficients {
    pub const IDENTITY: Self = Self { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };

    fn normalized(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        let scale = 1.0 / a0;
        Self { b0: b0 * scale, b1: b1 * scale, b2: b2 * scale, a1: a1 * scale, a2: a2 * scale }
    }

    /// Web Audio `lowpass`: `q_db` is the resonance in decibels.
    pub fn lowpass(frequency: f64, q_db: f64, sample_rate: f64) -> Self {
        let cutoff = (frequency / (sample_rate / 2.0)).clamp(0.0, 1.0);
        if cutoff >= 1.0 {
            return Self::IDENTITY;
        }
        if cutoff <= 0.0 {
            return Self { b0: 0.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };
        }
        let resonance = 10f64.powf(0.05 * q_db);
        let theta = PI * cutoff;
        let alpha = theta.sin() / (2.0 * resonance);
        let cosw = theta.cos();
        let beta = (1.0 - cosw) / 2.0;
        Self::normalized(beta, 2.0 * beta, beta, 1.0 + alpha, -2.0 * cosw, 1.0 - alpha)
    }

    /// Web Audio `peaking`: `q` is linear, `gain_db` the band gain.
    pub fn peaking(frequency: f64, q: f64, gain_db: f64, sample_rate: f64) -> Self {
        let a = 10f64.powf(gain_db / 40.0);
        let normalized = frequency / (sample_rate / 2.0);
        if normalized <= 0.0 || normalized >= 1.0 {
            return Self::IDENTITY;
        }
        if q <= 0.0 {
            return Self { b0: a * a, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };
        }
        let w0 = PI * normalized;
        let alpha = w0.sin() / (2.0 * q);
        let k = w0.cos();
        Self::normalized(
            1.0 + alpha * a,
            -2.0 * k,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * k,
            1.0 - alpha / a,
        )
    }

    /// RBJ Audio EQ Cookbook low-shelf filter (`q` is linear shelf slope/Q, default 0.707).
    pub fn low_shelf(frequency: f64, q: f64, gain_db: f64, sample_rate: f64) -> Self {
        let normalized = frequency / (sample_rate / 2.0);
        if normalized <= 0.0 || normalized >= 1.0 || gain_db.abs() < 1e-9 {
            return Self::IDENTITY;
        }
        let a = 10f64.powf(gain_db / 40.0);
        let q = q.max(0.1);
        let w0 = PI * normalized;
        let cosw = w0.cos();
        let sinw = w0.sin();
        let alpha = sinw / (2.0 * q);
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        Self::normalized(
            a * ((a + 1.0) - (a - 1.0) * cosw + two_sqrt_a_alpha),
            2.0 * a * ((a - 1.0) - (a + 1.0) * cosw),
            a * ((a + 1.0) - (a - 1.0) * cosw - two_sqrt_a_alpha),
            (a + 1.0) + (a - 1.0) * cosw + two_sqrt_a_alpha,
            -2.0 * ((a - 1.0) + (a + 1.0) * cosw),
            (a + 1.0) + (a - 1.0) * cosw - two_sqrt_a_alpha,
        )
    }

    /// RBJ Audio EQ Cookbook high-shelf filter (`q` is linear shelf slope/Q, default 0.707).
    pub fn high_shelf(frequency: f64, q: f64, gain_db: f64, sample_rate: f64) -> Self {
        let normalized = frequency / (sample_rate / 2.0);
        if normalized <= 0.0 || normalized >= 1.0 || gain_db.abs() < 1e-9 {
            return Self::IDENTITY;
        }
        let a = 10f64.powf(gain_db / 40.0);
        let q = q.max(0.1);
        let w0 = PI * normalized;
        let cosw = w0.cos();
        let sinw = w0.sin();
        let alpha = sinw / (2.0 * q);
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        Self::normalized(
            a * ((a + 1.0) + (a - 1.0) * cosw + two_sqrt_a_alpha),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * cosw),
            a * ((a + 1.0) + (a - 1.0) * cosw - two_sqrt_a_alpha),
            (a + 1.0) - (a - 1.0) * cosw + two_sqrt_a_alpha,
            2.0 * ((a - 1.0) - (a + 1.0) * cosw),
            (a + 1.0) - (a - 1.0) * cosw - two_sqrt_a_alpha,
        )
    }

    /// RBJ Audio EQ Cookbook 2nd-order low-pass filter (`q` is linear).
    pub fn low_pass_q(frequency: f64, q: f64, sample_rate: f64) -> Self {
        let normalized = frequency / (sample_rate / 2.0);
        if normalized >= 1.0 {
            return Self::IDENTITY;
        }
        if normalized <= 0.0 {
            return Self { b0: 0.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };
        }
        let w0 = PI * normalized;
        let cosw = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        Self::normalized(
            (1.0 - cosw) / 2.0,
            1.0 - cosw,
            (1.0 - cosw) / 2.0,
            1.0 + alpha,
            -2.0 * cosw,
            1.0 - alpha,
        )
    }

    /// RBJ Audio EQ Cookbook 2nd-order high-pass filter (`q` is linear).
    pub fn high_pass(frequency: f64, q: f64, sample_rate: f64) -> Self {
        let normalized = frequency / (sample_rate / 2.0);
        if normalized <= 0.0 {
            return Self::IDENTITY;
        }
        if normalized >= 1.0 {
            return Self { b0: 0.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };
        }
        let w0 = PI * normalized;
        let cosw = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        Self::normalized(
            (1.0 + cosw) / 2.0,
            -(1.0 + cosw),
            (1.0 + cosw) / 2.0,
            1.0 + alpha,
            -2.0 * cosw,
            1.0 - alpha,
        )
    }

    /// Builds biquad coefficients for a [`ParametricBand`], returning [`Self::IDENTITY`] if bypassed.
    pub fn from_parametric(band: &ParametricBand, sample_rate: f64) -> Self {
        if !band.is_active() || sample_rate <= 0.0 {
            return Self::IDENTITY;
        }
        let freq = band.frequency.clamp(10.0, (sample_rate * 0.49).max(10.0));
        let q = band.q.clamp(0.1, 20.0);
        match band.filter_type {
            FilterType::Peaking => Self::peaking(freq, q, band.gain_db, sample_rate),
            FilterType::LowShelf => Self::low_shelf(freq, q, band.gain_db, sample_rate),
            FilterType::HighShelf => Self::high_shelf(freq, q, band.gain_db, sample_rate),
            FilterType::LowPass => Self::low_pass_q(freq, q, sample_rate),
            FilterType::HighPass => Self::high_pass(freq, q, sample_rate),
        }
    }

    /// Exact frequency response magnitude in dB at `frequency` (Hz) for `sample_rate`.
    pub fn magnitude_db(&self, frequency: f64, sample_rate: f64) -> f64 {
        let w = 2.0 * PI * frequency / sample_rate;
        let cos1 = w.cos();
        let sin1 = w.sin();
        let cos2 = (2.0 * w).cos();
        let sin2 = (2.0 * w).sin();
        let num_re = self.b0 + self.b1 * cos1 + self.b2 * cos2;
        let num_im = -(self.b1 * sin1 + self.b2 * sin2);
        let den_re = 1.0 + self.a1 * cos1 + self.a2 * cos2;
        let den_im = -(self.a1 * sin1 + self.a2 * sin2);
        let num_sq = num_re * num_re + num_im * num_im;
        let den_sq = (den_re * den_re + den_im * den_im).max(1e-30);
        10.0 * (num_sq / den_sq).max(1e-30).log10()
    }

    /// BS.1770 K-weighting pre-filter (high shelf), as used by the renderer's loudness analysis.
    pub fn de_man_high_shelf(sample_rate: f64) -> Self {
        let gain_db = 3.999_843_853_97;
        let quality = 0.707_175_236_955_419_3;
        let frequency = 1_681.974_450_955_532;
        let k = (PI * frequency / sample_rate).tan();
        let high_gain = 10f64.powf(gain_db / 20.0);
        let band_gain = high_gain.powf(0.499_666_774_155);
        let denominator = 1.0 + k / quality + k * k;
        Self {
            b0: (high_gain + band_gain * k / quality + k * k) / denominator,
            b1: 2.0 * (k * k - high_gain) / denominator,
            b2: (high_gain - band_gain * k / quality + k * k) / denominator,
            a1: 2.0 * (k * k - 1.0) / denominator,
            a2: (1.0 - k / quality + k * k) / denominator,
        }
    }

    /// BS.1770 RLB high-pass, as used by the renderer's loudness analysis.
    pub fn de_man_high_pass(sample_rate: f64) -> Self {
        let quality = 0.500_327_037_325_395_3;
        let frequency = 38.135_470_876_139_82;
        let k = (PI * frequency / sample_rate).tan();
        let denominator = 1.0 + k / quality + k * k;
        Self {
            b0: 1.0,
            b1: -2.0,
            b2: 1.0,
            a1: 2.0 * (k * k - 1.0) / denominator,
            a2: (1.0 - k / quality + k * k) / denominator,
        }
    }
}

/// Direct form I biquad state for one channel.
#[derive(Clone, Copy, Debug, Default)]
pub struct BiquadState {
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl BiquadState {
    #[inline]
    pub fn process(&mut self, c: &BiquadCoefficients, sample: f64) -> f64 {
        let output = c.b0 * sample + c.b1 * self.x1 + c.b2 * self.x2 - c.a1 * self.y1 - c.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = sample;
        self.y2 = self.y1;
        // Flush denormals so long silences stay cheap.
        self.y1 = if output.abs() < 1e-30 { 0.0 } else { output };
        output
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

pub fn db_to_gain(db: f64) -> f64 {
    if db.is_finite() {
        10f64.powf(db / 20.0)
    } else {
        1.0
    }
}

pub fn gain_to_db(gain: f64) -> f64 {
    if gain > 0.0 {
        20.0 * gain.log10()
    } else {
        -200.0
    }
}

/// One-pole smoothing equivalent to Web Audio's `setTargetAtTime`.
#[derive(Clone, Copy, Debug)]
pub struct Smoothed {
    pub current: f64,
    pub target: f64,
    coefficient: f64,
}

impl Smoothed {
    pub fn new(value: f64, time_constant_seconds: f64, sample_rate: f64) -> Self {
        let coefficient = (-1.0 / (time_constant_seconds * sample_rate)).exp();
        Self { current: value, target: value, coefficient }
    }

    pub fn set_time_constant(&mut self, time_constant_seconds: f64, sample_rate: f64) {
        self.coefficient = (-1.0 / (time_constant_seconds * sample_rate)).exp();
    }

    #[inline]
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> f64 {
        self.current = self.target + (self.current - self.target) * self.coefficient;
        if (self.current - self.target).abs() < 1e-9 {
            self.current = self.target;
        }
        self.current
    }

    pub fn is_settled(&self) -> bool {
        self.current == self.target
    }

    /// Advances the smoother by `frames` samples at once and returns the new value.
    pub fn advance(&mut self, frames: usize) -> f64 {
        if self.is_settled() {
            return self.current;
        }
        self.current = self.target + (self.current - self.target) * self.coefficient.powi(frames as i32);
        if (self.current - self.target).abs() < 1e-6 {
            self.current = self.target;
        }
        self.current
    }
}

/// Look-ahead peak limiter standing in for the renderer's DynamicsCompressorNode
/// (threshold -1 dBFS, hard knee, ratio 20, 1 ms attack, 100 ms release, 6 ms look-ahead).
/// Gain reduction is reported in (negative) decibels like `DynamicsCompressorNode.reduction`.
pub struct Limiter {
    channels: usize,
    threshold_db: f64,
    threshold_linear: f32,
    ratio: f64,
    attack_coefficient: f64,
    release_coefficient: f64,
    delay: Vec<f32>,
    delay_frames: usize,
    write_index: usize,
    envelope_db: f64,
    pub reduction_db: f64,
}

impl Limiter {
    pub fn new(channels: usize, sample_rate: f64) -> Self {
        let channels = channels.max(1);
        let delay_frames = ((0.006 * sample_rate).round() as usize).max(1);
        let threshold_db = -1.0;
        Self {
            channels,
            threshold_db,
            threshold_linear: db_to_gain(threshold_db) as f32,
            ratio: 20.0,
            attack_coefficient: (-1.0 / (0.001 * sample_rate)).exp(),
            release_coefficient: (-1.0 / (0.1 * sample_rate)).exp(),
            delay: vec![0.0; delay_frames * channels],
            delay_frames,
            write_index: 0,
            envelope_db: 0.0,
            reduction_db: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.delay.fill(0.0);
        self.write_index = 0;
        self.envelope_db = 0.0;
        self.reduction_db = 0.0;
    }

    /// Processes one interleaved frame in place.
    #[inline]
    pub fn process_frame(&mut self, frame: &mut [f32]) {
        let mut peak = 0.0f32;
        for sample in frame.iter() {
            peak = peak.max(sample.abs());
        }
        let gain = if peak <= self.threshold_linear && self.envelope_db == 0.0 {
            // Fast path: below threshold with settled envelope, skip log10 and powf.
            self.reduction_db = 0.0;
            1.0f32
        } else {
            let target_db = if peak > self.threshold_linear {
                let level_db = gain_to_db(peak as f64);
                let compressed = self.threshold_db + (level_db - self.threshold_db) / self.ratio;
                compressed - level_db
            } else {
                0.0
            };
            let coefficient = if target_db < self.envelope_db {
                self.attack_coefficient
            } else {
                self.release_coefficient
            };
            self.envelope_db = target_db + (self.envelope_db - target_db) * coefficient;
            if self.envelope_db > -1e-6 {
                self.envelope_db = 0.0;
            }
            self.reduction_db = self.envelope_db;
            if self.envelope_db == 0.0 {
                1.0f32
            } else {
                db_to_gain(self.envelope_db) as f32
            }
        };
        let base = self.write_index * self.channels;
        for (channel, sample) in frame.iter_mut().enumerate().take(self.channels) {
            let delayed = self.delay[base + channel];
            self.delay[base + channel] = *sample;
            *sample = delayed * gain;
        }
        self.write_index = (self.write_index + 1) % self.delay_frames;
    }
}

/// Bauer stereophonic-to-binaural (BS2B) headphone crossfeed processor (default 700 Hz / 4.5 dB).
///
/// Reduces hard-panned listening fatigue on headphones while maintaining unity DC gain on mono
/// signals so loudness and headroom remain unchanged.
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
    /// Creates a BS2B crossfeed processor with standard Bauer parameters (700 Hz cutoff, 4.5 dB feed).
    pub fn new(sample_rate: f64) -> Self {
        Self::with_params(sample_rate, 700.0, 4.5)
    }

    pub fn with_params(sample_rate: f64, fcut_hz: f64, feed_db: f64) -> Self {
        let sr = sample_rate.max(8_000.0);
        let fc = fcut_hz.clamp(300.0, 2000.0);
        let feed_db = feed_db.clamp(1.0, 15.0);
        let gb_lo = 10f64.powf(-(feed_db * 10.0) / 200.0);
        let gb_hi = 1.0 - gb_lo;

        // Cross-feed single-pole low-pass filter
        let x_lo = (-2.0 * PI * fc / sr).exp();
        let b1_lo = x_lo;
        let a0_lo = gb_lo * (1.0 - x_lo);

        // Direct path high-shelf filter (compensated so mono sum stays flat)
        let fc_hi = fc * 2.0f64.powf((feed_db - 3.0) / 6.0);
        let x_hi = (-2.0 * PI * fc_hi / sr).exp();
        let b1_hi = x_hi;
        let a0_hi = 1.0 - gb_hi * (1.0 - x_hi) * 0.5;
        let a1_hi = -x_hi - gb_hi * (1.0 - x_hi) * 0.5;

        // Normalize so DC gain of (direct + cross) on mono equals exactly 1.0.
        let dc_direct = (a0_hi + a1_hi) / (1.0 - b1_hi);
        let dc_cross = a0_lo / (1.0 - b1_lo);
        let gain = 1.0 / (dc_direct + dc_cross).max(1e-6);

        Self {
            a0_lo,
            b1_lo,
            a0_hi,
            a1_hi,
            b1_hi,
            gain,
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
        // Direct high-shelf path
        let hi_l = self.a0_hi * left + self.a1_hi * self.prev_l + self.b1_hi * self.hi_l;
        let hi_r = self.a0_hi * right + self.a1_hi * self.prev_r + self.b1_hi * self.hi_r;
        self.prev_l = left;
        self.prev_r = right;
        self.hi_l = if hi_l.abs() < 1e-30 { 0.0 } else { hi_l };
        self.hi_r = if hi_r.abs() < 1e-30 { 0.0 } else { hi_r };

        // Cross-channel low-pass path
        let lo_l = self.a0_lo * left + self.b1_lo * self.lo_l;
        let lo_r = self.a0_lo * right + self.b1_lo * self.lo_r;
        self.lo_l = if lo_l.abs() < 1e-30 { 0.0 } else { lo_l };
        self.lo_r = if lo_r.abs() < 1e-30 { 0.0 } else { lo_r };

        ((self.hi_l + self.lo_r) * self.gain, (self.hi_r + self.lo_l) * self.gain)
    }
}

/// Triangular Probability Density Function (TPDF) dither for 16-bit integer output conversion.
#[derive(Clone, Copy, Debug)]
pub struct TpdfDither {
    state: u64,
}

impl Default for TpdfDither {
    fn default() -> Self {
        Self { state: 0x9e37_79b9_7f4a_7c15 }
    }
}

impl TpdfDither {
    #[inline]
    fn next_uniform(&mut self) -> f32 {
        // xorshift64*
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        let bits = (x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as u32;
        bits as f32 * (1.0 / 16_777_216.0)
    }

    /// Adds 1 LSB of TPDF dither at 16-bit precision and quantizes to `i16`.
    #[inline]
    pub fn quantize_i16(&mut self, sample: f32) -> i16 {
        let dither = (self.next_uniform() - self.next_uniform()) / 32_768.0;
        let scaled = ((sample + dither).clamp(-1.0, 1.0) * 32_767.0).round();
        scaled.clamp(i16::MIN as f32, i16::MAX as f32) as i16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaking_with_zero_gain_is_transparent() {
        let c = BiquadCoefficients::peaking(1000.0, 1.41, 0.0, 48_000.0);
        assert!((c.b0 - 1.0).abs() < 1e-12);
        assert!((c.b1 - c.a1).abs() < 1e-12);
        assert!((c.b2 - c.a2).abs() < 1e-12);
    }

    #[test]
    fn lowpass_passes_dc() {
        let c = BiquadCoefficients::lowpass(240.0, 1.0, 16_000.0);
        let dc_gain = (c.b0 + c.b1 + c.b2) / (1.0 + c.a1 + c.a2);
        assert!((dc_gain - 1.0).abs() < 1e-9);
    }

    #[test]
    fn limiter_holds_loud_signal_near_threshold() {
        let mut limiter = Limiter::new(1, 48_000.0);
        let mut last = 0.0f32;
        for _ in 0..48_000 {
            let mut frame = [1.5f32];
            limiter.process_frame(&mut frame);
            last = frame[0];
        }
        assert!(last < 0.95, "limited output {last}");
        assert!(limiter.reduction_db < -0.5);
    }

    #[test]
    fn low_shelf_and_high_shelf_hit_target_gain() {
        let ls = BiquadCoefficients::low_shelf(100.0, 0.707, 6.0, 48_000.0);
        assert!((ls.magnitude_db(20.0, 48_000.0) - 6.0).abs() < 0.35);
        assert!(ls.magnitude_db(10_000.0, 48_000.0).abs() < 0.1);

        let hs = BiquadCoefficients::high_shelf(8_000.0, 0.707, -4.0, 48_000.0);
        assert!(hs.magnitude_db(100.0, 48_000.0).abs() < 0.1);
        assert!((hs.magnitude_db(18_000.0, 48_000.0) + 4.0).abs() < 0.6);
    }

    #[test]
    fn bs2b_crossfeed_feeds_hard_panned_left_into_right_and_preserves_mono_dc() {
        let mut cf = CrossfeedProcessor::new(48_000.0);
        let mut out = (0.0, 0.0);
        // Mono DC stays at unity gain
        for _ in 0..4_000 {
            out = cf.process_stereo(0.5, 0.5);
        }
        assert!((out.0 - 0.5).abs() < 1e-3, "mono left {}", out.0);
        assert!((out.1 - 0.5).abs() < 1e-3, "mono right {}", out.1);

        // Hard-panned left DC bleeds into right channel
        cf.reset();
        for _ in 0..4_000 {
            out = cf.process_stereo(1.0, 0.0);
        }
        assert!(out.0 > 0.5 && out.0 < 1.0, "hard-panned left {}", out.0);
        assert!(out.1 > 0.15 && out.1 < 0.7, "hard-panned right bleed {}", out.1);
    }

    #[test]
    fn tpdf_dither_stays_within_one_lsb_for_silence() {
        let mut dither = TpdfDither::default();
        for _ in 0..1024 {
            let s = dither.quantize_i16(0.0);
            assert!(s.abs() <= 1, "silence dither exceeded 1 LSB: {s}");
        }
    }
}
