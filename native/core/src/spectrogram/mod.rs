//! A time-by-frequency picture of a whole file, the view people open Spek for: each column is a
//! slice of the track, each row a frequency, and the colour how loud it is there. The file is
//! read once from start to end, a few windows per column, so even an hour-long mix stays small
//! in memory.

mod palette;
mod plan;

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub use palette::colour;

use crate::decode::AudioFile;
use crate::error::{CoreError, Result};
use crate::fft::fft;
use plan::{windows, Window};

/// Samples per FFT: 1,024 rows, 21.5 Hz apart at 44.1 kHz.
pub const FFT: usize = 2048;
pub const BINS: usize = FFT / 2;
/// The quietest level drawn (dBFS); anything below is black.
pub const MIN_DB: f32 = -120.0;

/// Levels in dBFS (`MIN_DB` to 0), with what's known about the file they came from.
pub struct Spectrogram {
    pub columns: usize,
    /// `levels[column * BINS + bin]`, bin 0 being 0 Hz.
    pub levels: Vec<f32>,
    pub sample_rate: u32,
    pub channels: usize,
    pub bits_per_sample: Option<u8>,
    pub duration: f64,
}

impl Spectrogram {
    /// The highest frequency drawn (the top row).
    pub fn nyquist_hz(&self) -> f64 {
        f64::from(self.sample_rate) / 2.0
    }

    /// BGRA pixels, `columns` wide and `BINS` tall, highest frequency on top.
    pub fn pixels_bgra(&self) -> Vec<u8> {
        let mut pixels = vec![0; self.columns * BINS * 4];
        for column in 0..self.columns {
            for bin in 0..BINS {
                let level = self.levels[column * BINS + bin];
                let [r, g, b] = colour((level - MIN_DB) / -MIN_DB);
                let at = ((BINS - 1 - bin) * self.columns + column) * 4;
                pixels[at..at + 4].copy_from_slice(&[b, g, r, 255]);
            }
        }
        pixels
    }
}

/// Draws `path` across `columns` columns. `progress` goes from 0 to 1,000 as the file is read.
pub fn render(
    path: &Path,
    columns: usize,
    cancel: &AtomicBool,
    progress: &AtomicU32,
) -> Result<Spectrogram> {
    let mut file = AudioFile::open(path)?;
    if file.is_dsd {
        return Err(CoreError::Unsupported(
            "DSD files can't be drawn yet".into(),
        ));
    }
    let rate = file.sample_rate.max(1);
    let total = file
        .num_frames
        .or_else(|| {
            file.duration
                .map(|seconds| (seconds * f64::from(rate)) as u64)
        })
        .unwrap_or(0);
    if total < FFT as u64 {
        return Err(CoreError::Unsupported(
            "the file is too short, or doesn't say how long it is".into(),
        ));
    }
    let columns = columns.max(1);
    let plan = windows(total, columns, FFT);
    let mut power = vec![0.0f64; columns * BINS];
    let mut counts = vec![0u32; columns];
    let mut analyser = Analyser::new();
    let channels = file.channels.max(1);
    let (mut buffer, mut base, mut next) = (Vec::<f32>::new(), 0u64, 0usize);
    let mut decoded = Vec::new();
    while next < plan.len() {
        if cancel.load(Ordering::Relaxed) {
            return Err(CoreError::Cancelled);
        }
        decoded.clear();
        if file.next_chunk(&mut decoded)?.is_none() {
            break;
        }
        buffer.extend(
            decoded
                .chunks_exact(channels)
                .map(|frame| frame.iter().sum::<f32>() / channels as f32),
        );
        let end = base + buffer.len() as u64;
        while let Some(&Window { start, column }) = plan.get(next) {
            if start + FFT as u64 > end {
                break;
            }
            let at = (start - base) as usize;
            analyser.add(&buffer[at..at + FFT], &mut power[column * BINS..][..BINS]);
            counts[column] += 1;
            next += 1;
        }
        // Keep only what the next window still needs.
        let keep_from = plan.get(next).map_or(end, |window| window.start);
        let drop = (keep_from.saturating_sub(base) as usize).min(buffer.len());
        buffer.drain(..drop);
        base += drop as u64;
        progress.store((base * 1_000 / total).min(1_000) as u32, Ordering::Relaxed);
    }
    progress.store(1_000, Ordering::Relaxed);
    Ok(Spectrogram {
        columns,
        levels: levels(&power, &counts),
        sample_rate: rate,
        channels: file.channels,
        bits_per_sample: file.bits_per_sample,
        duration: total as f64 / f64::from(rate),
    })
}

/// Averaged power per column turned into dBFS, where a full-scale sine reads 0 dB.
fn levels(power: &[f64], counts: &[u32]) -> Vec<f32> {
    // A Hann window's samples sum to FFT / 2, and a sine's energy splits between ±f.
    let scale = 4.0 / (FFT as f64 / 2.0).powi(2);
    power
        .as_chunks::<BINS>()
        .0
        .iter()
        .zip(counts)
        .flat_map(|(column, &count)| {
            column.iter().map(move |&sum| {
                if count == 0 {
                    return MIN_DB;
                }
                let db = 10.0 * (sum / f64::from(count) * scale).max(1e-30).log10();
                (db as f32).clamp(MIN_DB, 0.0)
            })
        })
        .collect()
}

/// One windowed FFT at a time, its power added to a column.
struct Analyser {
    window: Vec<f64>,
    re: Vec<f64>,
    im: Vec<f64>,
}

impl Analyser {
    fn new() -> Self {
        let window = (0..FFT)
            .map(|i| {
                let phase = 2.0 * std::f64::consts::PI * i as f64 / FFT as f64;
                0.5 - 0.5 * phase.cos()
            })
            .collect();
        Self {
            window,
            re: vec![0.0; FFT],
            im: vec![0.0; FFT],
        }
    }

    fn add(&mut self, samples: &[f32], power: &mut [f64]) {
        for ((re, sample), weight) in self.re.iter_mut().zip(samples).zip(&self.window) {
            *re = f64::from(*sample) * weight;
        }
        self.im.fill(0.0);
        fft(&mut self.re, &mut self.im);
        for (bin, sum) in power.iter_mut().enumerate() {
            *sum += self.re[bin].powi(2) + self.im[bin].powi(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_scale_sine_reads_near_zero_db_in_its_bin() {
        let mut analyser = Analyser::new();
        let mut power = vec![0.0; BINS];
        // Exactly on bin 100, so the window's peak is there.
        let samples: Vec<f32> = (0..FFT)
            .map(|n| (2.0 * std::f64::consts::PI * 100.0 * n as f64 / FFT as f64).sin() as f32)
            .collect();
        analyser.add(&samples, &mut power);
        let levels = levels(&power, &[1]);
        assert!(levels[100].abs() < 0.5, "{}", levels[100]);
        assert!(levels[400] <= -100.0);
    }

    #[test]
    fn columns_with_nothing_read_are_silent() {
        let levels = levels(&vec![1.0; BINS * 2], &[1, 0]);
        assert!(levels[BINS..].iter().all(|level| *level == MIN_DB));
    }

    #[test]
    fn the_top_row_is_the_highest_frequency() {
        let mut levels = vec![MIN_DB; BINS];
        levels[BINS - 1] = 0.0;
        let picture = Spectrogram {
            columns: 1,
            levels,
            sample_rate: 44_100,
            channels: 2,
            bits_per_sample: Some(16),
            duration: 1.0,
        };
        let pixels = picture.pixels_bgra();
        assert_ne!(&pixels[..3], &[0, 0, 0]);
        assert_eq!(&pixels[pixels.len() - 4..pixels.len() - 1], &[0, 0, 0]);
    }
}
