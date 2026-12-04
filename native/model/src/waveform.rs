//! Waveform peaks for the player: read from the shared `.wf` cache, or decoded and cached the way
//! Electron's waveform cache does. Blocking; the app runs it off the main thread.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use playhead_core::analysis::{self, AnalysisOptions};
use playhead_core::cache::{self, WAVEFORM_MAX_BYTES};

use crate::records::LibraryTrack;

/// Absolute peaks of the first channel, each 0 to 1, normalised so the loudest is 1 (wavesurfer's
/// `normalize: true`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Waveform {
    pub peaks: Vec<f32>,
}

impl Waveform {
    pub fn from_channel(channel: impl IntoIterator<Item = f64>) -> Self {
        let peaks: Vec<f32> = channel
            .into_iter()
            .map(|value| value.abs() as f32)
            .collect();
        let max = peaks.iter().copied().fold(0.0_f32, f32::max);
        if max <= f32::EPSILON {
            return Self { peaks };
        }
        Self {
            peaks: peaks.into_iter().map(|peak| peak / max).collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.peaks.is_empty()
    }

    /// The loudest peak in each of `columns` equal slices, for drawing one bar per pixel.
    pub fn columns(&self, columns: usize) -> Vec<f32> {
        if columns == 0 || self.peaks.is_empty() {
            return Vec::new();
        }
        let len = self.peaks.len();
        (0..columns)
            .map(|column| {
                let start = column * len / columns;
                let end = ((column + 1) * len / columns).max(start + 1).min(len);
                self.peaks[start.min(len - 1)..end]
                    .iter()
                    .copied()
                    .fold(0.0, f32::max)
            })
            .collect()
    }
}

/// The cached waveform for a local track, if the file has not changed since it was written.
pub fn cached(directory: &Path, track: &LibraryTrack) -> Option<Waveform> {
    let entry = cache::read_waveform(directory, &track.id, &track.path)?;
    let channel = entry.peaks.into_iter().next()?;
    Some(Waveform::from_channel(channel))
}

/// Decodes the file for its peaks and writes them to the shared cache.
pub fn analyze(directory: &Path, track: &LibraryTrack, cancel: &AtomicBool) -> Option<Waveform> {
    let options = AnalysisOptions {
        peaks: true,
        bpm: false,
        key: false,
        loudness: false,
        fallback_duration: track.duration,
    };
    let result = analysis::analyze_file(Path::new(&track.path), options, cancel).ok()?;
    let peaks: Vec<f64> = result.peaks?.into_iter().map(f64::from).collect();
    if let Err(error) = cache::write_waveform(
        directory,
        &track.id,
        &track.path,
        result.duration,
        std::slice::from_ref(&peaks),
        WAVEFORM_MAX_BYTES,
    ) {
        log::warn!("could not cache the waveform of {}: {error}", track.path);
    }
    Some(Waveform::from_channel(peaks))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_and_buckets_peaks() {
        let waveform = Waveform::from_channel([0.1, -0.5, 0.25, 0.0]);
        assert_eq!(waveform.peaks, vec![0.2, 1.0, 0.5, 0.0]);
        assert_eq!(waveform.columns(2), vec![1.0, 0.5]);
        assert_eq!(waveform.columns(8).len(), 8);
    }
}
