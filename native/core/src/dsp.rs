//! Filters and dynamics shared by analysis and playback. Filter formulas follow the Web Audio
//! specification (as implemented in Chromium) so results match the Electron renderer's graph.

use std::f64::consts::PI;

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
}
