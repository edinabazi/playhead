//! A look-ahead brick-wall limiter that never lets a sample past its ceiling.
//!
//! Each frame's required gain (ceiling ÷ peak) is held at its minimum over the look-ahead
//! window, then averaged over the same window. The average reaches the required gain exactly
//! when that frame leaves the delay line, so the attack is a smooth ramp and the output can't
//! overshoot. Release is a one-pole glide back up. While it is `engaged == false` the limiter
//! is only a delay line (gain exactly 1), so turning it on and off never shifts the audio.

use super::{db_to_gain, gain_to_db};

/// 5 ms of look-ahead: long enough for a gentle attack, short enough to keep latency low.
const LOOKAHEAD_SECONDS: f64 = 0.005;
const RELEASE_SECONDS: f64 = 0.15;
/// The ceiling: −0.3 dBFS leaves room for the reconstruction filter's inter-sample peaks.
pub const LIMITER_CEILING_DB: f64 = -0.3;

pub struct Limiter {
    channels: usize,
    ceiling: f32,
    window: usize,
    release: f64,
    /// Interleaved delay line, `window` frames long.
    delay: Vec<f32>,
    write: usize,
    /// Required gains of the last `window` frames, a ring buffer.
    required: Vec<f32>,
    /// Indices into `required` forming a monotonic queue whose front is the window minimum.
    queue: Vec<usize>,
    queue_head: usize,
    queue_len: usize,
    /// The held minima of the last `window` frames, and their running sum.
    held: Vec<f32>,
    held_sum: f64,
    /// How many held minima sit below 1; at zero the sum is reset exactly, so gain returns to
    /// exactly 1 and quiet audio passes bit-exact.
    held_below: usize,
    frame_count: usize,
    /// False after running as a plain delay: the gain history is stale and must be refilled.
    primed: bool,
    gain: f64,
    pub engaged: bool,
    pub reduction_db: f64,
}

impl Limiter {
    pub fn new(channels: usize, sample_rate: f64) -> Self {
        let channels = channels.max(1);
        let window = ((LOOKAHEAD_SECONDS * sample_rate).round() as usize).max(1);
        Self {
            channels,
            ceiling: db_to_gain(LIMITER_CEILING_DB) as f32,
            window,
            release: (-1.0 / (RELEASE_SECONDS * sample_rate)).exp(),
            delay: vec![0.0; window * channels],
            write: 0,
            required: vec![1.0; window],
            queue: vec![0; window],
            queue_head: 0,
            queue_len: 0,
            held: vec![1.0; window],
            held_sum: window as f64,
            held_below: 0,
            frame_count: 0,
            primed: false,
            gain: 1.0,
            engaged: false,
            reduction_db: 0.0,
        }
    }

    /// How many frames the limiter delays the signal by.
    pub fn latency_frames(&self) -> usize {
        self.window
    }

    pub fn reset(&mut self) {
        self.delay.fill(0.0);
        self.write = 0;
        self.required.fill(1.0);
        self.queue_head = 0;
        self.queue_len = 0;
        self.held.fill(1.0);
        self.held_sum = self.window as f64;
        self.held_below = 0;
        self.frame_count = 0;
        self.primed = true;
        self.gain = 1.0;
        self.reduction_db = 0.0;
    }

    /// The minimum required gain over the last `window` frames, after pushing `value` at `slot`.
    fn push_minimum(&mut self, slot: usize, value: f32) -> f32 {
        let window = self.window;
        // Drop the front if it has slid out of the window.
        if self.queue_len > 0 {
            let front = self.queue[self.queue_head];
            let age = (slot + window - front) % window;
            if age == 0 && self.frame_count >= window {
                self.queue_head = (self.queue_head + 1) % window;
                self.queue_len -= 1;
            }
        }
        // Drop larger values from the back: they can never be the minimum again.
        while self.queue_len > 0 {
            let back = (self.queue_head + self.queue_len - 1) % window;
            if self.required[self.queue[back]] >= value {
                self.queue_len -= 1;
            } else {
                break;
            }
        }
        self.required[slot] = value;
        let back = (self.queue_head + self.queue_len) % window;
        self.queue[back] = slot;
        self.queue_len += 1;
        self.required[self.queue[self.queue_head]]
    }

    /// Processes one interleaved frame in place.
    #[inline]
    pub fn process_frame(&mut self, frame: &mut [f32]) {
        let slot = self.write;
        let base = slot * self.channels;
        if !self.engaged && self.gain >= 1.0 {
            // A plain delay: the output is the input `window` frames ago, untouched.
            for (channel, sample) in frame.iter_mut().enumerate().take(self.channels) {
                std::mem::swap(&mut self.delay[base + channel], sample);
            }
            self.write = (slot + 1) % self.window;
            self.reduction_db = 0.0;
            self.primed = false;
            return;
        }
        if !self.primed {
            self.required.fill(1.0);
            self.held.fill(1.0);
            self.held_sum = self.window as f64;
            self.held_below = 0;
            self.queue_len = 0;
            self.frame_count = 0;
            self.primed = true;
        }

        let mut peak = 0.0f32;
        for sample in frame.iter().take(self.channels) {
            peak = peak.max(sample.abs());
        }
        let required = if self.engaged && peak > self.ceiling {
            self.ceiling / peak
        } else {
            1.0
        };
        let minimum = self.push_minimum(slot, required);
        let previous = self.held[slot];
        self.held_below =
            self.held_below + usize::from(minimum < 1.0) - usize::from(previous < 1.0);
        self.held[slot] = minimum;
        self.held_sum = if self.held_below == 0 {
            self.window as f64
        } else {
            self.held_sum + minimum as f64 - previous as f64
        };
        self.frame_count = self.frame_count.saturating_add(1);
        let target = (self.held_sum / self.window as f64).min(1.0);

        self.gain = if target < self.gain {
            target
        } else {
            target + (self.gain - target) * self.release
        };
        if self.gain > 1.0 - 1e-7 {
            self.gain = 1.0;
        }
        let gain = self.gain as f32;
        for (channel, sample) in frame.iter_mut().enumerate().take(self.channels) {
            let delayed = self.delay[base + channel];
            self.delay[base + channel] = *sample;
            // The average can sit a rounding error above the exact required gain.
            *sample = (delayed * gain).clamp(-self.ceiling, self.ceiling);
        }
        self.write = (slot + 1) % self.window;
        self.reduction_db = if self.gain < 1.0 {
            gain_to_db(self.gain)
        } else {
            0.0
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(limiter: &mut Limiter, input: &[f32]) -> Vec<f32> {
        input
            .iter()
            .map(|&s| {
                let mut frame = [s, s];
                limiter.process_frame(&mut frame);
                frame[0]
            })
            .collect()
    }

    #[test]
    fn never_passes_the_ceiling() {
        let mut limiter = Limiter::new(2, 48_000.0);
        limiter.engaged = true;
        let ceiling = db_to_gain(LIMITER_CEILING_DB) as f32;
        // A loud tone with a sudden +12 dB spike.
        let input: Vec<f32> = (0..48_000)
            .map(|i| {
                let s = (i as f32 * 0.13).sin() * 1.4;
                if (20_000..20_010).contains(&i) {
                    s * 4.0
                } else {
                    s
                }
            })
            .collect();
        let output = run(&mut limiter, &input);
        let peak = output.iter().fold(0.0f32, |p, s| p.max(s.abs()));
        assert!(peak <= ceiling + 1e-6, "peak {peak} over ceiling {ceiling}");
        assert!(limiter.reduction_db < -1.0);
    }

    #[test]
    fn leaves_quiet_audio_untouched_apart_from_the_delay() {
        let mut limiter = Limiter::new(2, 48_000.0);
        limiter.engaged = true;
        let input: Vec<f32> = (0..4_800).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        let output = run(&mut limiter, &input);
        let delay = limiter.latency_frames();
        for (i, &s) in output.iter().enumerate().skip(delay) {
            assert_eq!(s, input[i - delay]);
        }
    }

    #[test]
    fn disengaged_is_a_bit_exact_delay() {
        let mut limiter = Limiter::new(2, 44_100.0);
        let input: Vec<f32> = (0..2_000)
            .map(|i| ((i * 7919) % 2001) as f32 / 1000.0 - 1.0)
            .collect();
        let output = run(&mut limiter, &input);
        let delay = limiter.latency_frames();
        for (i, &s) in output.iter().enumerate().skip(delay) {
            assert_eq!(s, input[i - delay]);
        }
    }

    #[test]
    fn a_full_scale_tone_is_limited_without_clipping_distortion() {
        // A 1 kHz tone at +3 dBFS: the output stays a sine (no flat tops) at the ceiling.
        let mut limiter = Limiter::new(2, 48_000.0);
        limiter.engaged = true;
        let input: Vec<f32> = (0..48_000)
            .map(|i| (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48_000.0).sin() * 1.41)
            .collect();
        let output = run(&mut limiter, &input);
        let ceiling = db_to_gain(LIMITER_CEILING_DB) as f32;
        let tail = &output[24_000..];
        let at_ceiling = tail.iter().filter(|s| s.abs() >= ceiling - 1e-6).count();
        // A sine sampled at 48 samples per cycle touches its peak on ~2 samples per cycle, not 12%.
        assert!(
            at_ceiling * 100 / tail.len() < 5,
            "{at_ceiling} samples at the ceiling"
        );
    }
}
