//! The averaged spectrum of a file and what its top end says. A lossy encoder throws away
//! everything above a cutoff (about 16 kHz for a 128 kbps MP3), and decoding it back to a
//! lossless file keeps that hole: the spectrum falls off a cliff and stays at the noise floor.
//! Real recordings roll off gradually, so the test is for a cliff, not for quiet highs.

use crate::fft::fft;

/// Samples per spectrum frame: 10.8 Hz bins at 44.1 kHz.
pub const FRAME: usize = 4096;
/// Bins averaged into one band (≈170 Hz at 44.1 kHz), so single tones don't look like edges.
const BAND_BINS: usize = 16;
/// Bands compared on each side of a candidate edge (≈690 Hz).
const SIDE_BANDS: usize = 4;
/// Frames quieter than this (dBFS, RMS) say nothing about the spectrum.
const SILENT_DB: f64 = -50.0;
/// Fewer loud frames than this and there's no verdict.
const MIN_FRAMES: usize = 8;
/// An edge drops at least this much…
const CLIFF_DB: f64 = 18.0;
/// …and nothing above it comes back within this much of the level below it.
const STAYS_DOWN_DB: f64 = 12.0;
/// Edges are looked for above this, and below 1 kHz short of Nyquist.
const SEARCH_FROM_HZ: f64 = 11_000.0;
/// At 44.1/48 kHz, an edge at or below this is a lossy encoder's; above it, a 320 kbps MP3 and a
/// master with a steep anti-alias filter look the same, so it passes.
const LOSSY_BELOW_HZ: f64 = 19_600.0;
/// In a hi-res file, an edge at or below this means it was a CD (or 48 kHz) file first.
const UPSAMPLED_BELOW_HZ: f64 = 24_500.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    /// The top end looks like a real recording's.
    Genuine,
    /// Stops dead at `cutoff_hz`: decoded from a lossy file.
    Lossy { cutoff_hz: f64 },
    /// A hi-res file with nothing above `cutoff_hz`: upsampled from a CD-rate one.
    Upsampled { cutoff_hz: f64 },
    /// Too quiet or too short to say.
    Unknown,
}

pub struct Spectrum {
    sample_rate: u32,
    power: Vec<f64>,
    frames: usize,
    window: Vec<f64>,
}

impl Spectrum {
    pub fn new(sample_rate: u32) -> Self {
        let window = (0..FRAME)
            .map(|i| {
                let phase = 2.0 * std::f64::consts::PI * i as f64 / (FRAME - 1) as f64;
                0.5 - 0.5 * phase.cos()
            })
            .collect();
        Self {
            sample_rate,
            power: vec![0.0; FRAME / 2],
            frames: 0,
            window,
        }
    }

    /// Adds one frame of `FRAME` mono samples, unless it's near silence.
    pub fn add(&mut self, mono: &[f32]) {
        if mono.len() != FRAME {
            return;
        }
        let rms = (mono.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / FRAME as f64).sqrt();
        if 20.0 * rms.max(1e-12).log10() < SILENT_DB {
            return;
        }
        let mut re: Vec<f64> = mono
            .iter()
            .zip(&self.window)
            .map(|(s, w)| f64::from(*s) * w)
            .collect();
        let mut im = vec![0.0; FRAME];
        fft(&mut re, &mut im);
        for (bin, power) in self.power.iter_mut().enumerate() {
            *power += re[bin].powi(2) + im[bin].powi(2);
        }
        self.frames += 1;
    }

    /// Mean level per band, in dB, and each band's width in Hz.
    fn bands(&self) -> (Vec<f64>, f64) {
        let bin_hz = f64::from(self.sample_rate) / FRAME as f64;
        let levels = self
            .power
            .as_chunks::<BAND_BINS>()
            .0
            .iter()
            .map(|band| {
                let mean = band.iter().sum::<f64>() / (BAND_BINS * self.frames.max(1)) as f64;
                10.0 * mean.max(1e-30).log10()
            })
            .collect();
        (levels, bin_hz * BAND_BINS as f64)
    }

    /// Where the spectrum falls off a cliff and never comes back, in Hz.
    pub fn cutoff(&self) -> Option<f64> {
        let (levels, band_hz) = self.bands();
        let nyquist = f64::from(self.sample_rate) / 2.0;
        let first = (SEARCH_FROM_HZ / band_hz).ceil() as usize;
        let last = (((nyquist - 1_000.0) / band_hz) as usize).min(levels.len());
        let mean = |range: std::ops::Range<usize>| {
            let count = range.len().max(1) as f64;
            levels[range].iter().sum::<f64>() / count
        };
        let mut best: Option<(usize, f64)> = None;
        for edge in first.max(SIDE_BANDS)..last.saturating_sub(SIDE_BANDS) {
            let below = mean(edge - SIDE_BANDS..edge);
            let above = mean(edge..edge + SIDE_BANDS);
            let drop = below - above;
            if drop < CLIFF_DB || best.is_some_and(|(_, d)| d >= drop) {
                continue;
            }
            let highest_after = levels[edge..last].iter().copied().fold(f64::MIN, f64::max);
            if highest_after < below - STAYS_DOWN_DB {
                best = Some((edge, drop));
            }
        }
        best.map(|(edge, _)| edge as f64 * band_hz)
    }

    pub fn verdict(&self) -> Verdict {
        if self.frames < MIN_FRAMES {
            return Verdict::Unknown;
        }
        let Some(cutoff_hz) = self.cutoff() else {
            return Verdict::Genuine;
        };
        if self.sample_rate >= 88_200 {
            return if cutoff_hz <= LOSSY_BELOW_HZ {
                Verdict::Lossy { cutoff_hz }
            } else if cutoff_hz <= UPSAMPLED_BELOW_HZ {
                Verdict::Upsampled { cutoff_hz }
            } else {
                Verdict::Genuine
            };
        }
        if cutoff_hz <= LOSSY_BELOW_HZ {
            Verdict::Lossy { cutoff_hz }
        } else {
            Verdict::Genuine
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tone cluster up to `top_hz`, falling `tilt_db` per octave above
    /// 1 kHz, over a dither-level noise floor.
    fn signal(rate: u32, seconds: f64, top_hz: f64, tilt_db: f64) -> Vec<f32> {
        let mut state = 0x2545_f491_u64;
        let mut noise = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % 10_000) as f64 / 10_000.0 - 0.5
        };
        // Log-spaced lows, then a tone every 100 Hz so every band above 1 kHz holds some.
        let lows = (0..40).map(|i| 60.0 * (1_000.0f64 / 60.0).powf(f64::from(i) / 40.0));
        let highs = (0..)
            .map(|i| 1_000.0 + 100.0 * f64::from(i))
            .take_while(|hz| *hz <= top_hz);
        let tones: Vec<(f64, f64, f64)> = lows
            .chain(highs)
            .map(|hz| {
                let octaves = (hz / 1_000.0).log2().max(0.0);
                let gain = 10f64.powf(-tilt_db * octaves / 20.0) * 0.01;
                (hz, gain, noise() * std::f64::consts::TAU)
            })
            .collect();
        let frames = (seconds * f64::from(rate)) as usize;
        (0..frames)
            .map(|n| {
                let t = n as f64 / f64::from(rate);
                let music: f64 = tones
                    .iter()
                    .map(|(hz, gain, phase)| gain * (std::f64::consts::TAU * hz * t + phase).sin())
                    .sum();
                (music + noise() * 3e-5) as f32
            })
            .collect()
    }

    fn judge(rate: u32, top_hz: f64, tilt_db: f64) -> Verdict {
        let samples = signal(rate, 1.2, top_hz, tilt_db);
        let mut spectrum = Spectrum::new(rate);
        for frame in samples.as_chunks::<FRAME>().0 {
            spectrum.add(frame);
        }
        spectrum.verdict()
    }

    #[test]
    fn a_full_band_recording_passes_even_as_it_rolls_off() {
        assert_eq!(judge(44_100, 21_500.0, 0.0), Verdict::Genuine);
        assert_eq!(judge(44_100, 21_500.0, 4.0), Verdict::Genuine);
    }

    #[test]
    fn a_hard_stop_at_sixteen_kilohertz_is_a_lossy_source() {
        let Verdict::Lossy { cutoff_hz } = judge(44_100, 16_000.0, 0.0) else {
            panic!("expected a lossy verdict");
        };
        assert!((15_500.0..16_500.0).contains(&cutoff_hz), "{cutoff_hz}");
    }

    #[test]
    fn hi_res_with_nothing_above_cd_range_is_upsampled() {
        assert!(matches!(
            judge(96_000, 21_000.0, 0.0),
            Verdict::Upsampled { .. }
        ));
    }

    #[test]
    fn silence_gives_no_verdict() {
        let mut spectrum = Spectrum::new(44_100);
        for _ in 0..20 {
            spectrum.add(&[0.0; FRAME]);
        }
        assert_eq!(spectrum.verdict(), Verdict::Unknown);
    }
}
