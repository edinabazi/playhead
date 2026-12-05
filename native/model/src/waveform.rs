//! Waveform peaks for the player: read from the shared `.wf` cache, or decoded and cached the way
//! Electron's waveform cache does (decoding is in `analysis::run`). Blocking; the app runs it off
//! the main thread.

use std::path::Path;
use std::sync::{Arc, Mutex};

use playhead_core::cache;

use crate::records::LibraryTrack;

/// Absolute peaks of the first channel, each 0 to 1, normalised so the loudest is 1 (wavesurfer's
/// `normalize: true`). Caches the last rendered column-width projection so 30 Hz playback paints
/// do not rescan up to 24,000 peaks every frame.
#[derive(Debug, Default)]
pub struct Waveform {
    pub peaks: Vec<f32>,
    cached: Mutex<Option<(usize, Arc<[f32]>)>>,
}

impl Clone for Waveform {
    fn clone(&self) -> Self {
        Self {
            peaks: self.peaks.clone(),
            cached: Mutex::new(self.cached.lock().ok().and_then(|c| c.clone())),
        }
    }
}

impl PartialEq for Waveform {
    fn eq(&self, other: &Self) -> bool {
        self.peaks == other.peaks
    }
}

impl Waveform {
    pub fn from_channel(channel: impl IntoIterator<Item = f64>) -> Self {
        let peaks: Vec<f32> = channel
            .into_iter()
            .map(|value| value.abs() as f32)
            .collect();
        let max = peaks.iter().copied().fold(0.0_f32, f32::max);
        let peaks = if max <= f32::EPSILON {
            peaks
        } else {
            let inv = 1.0 / max;
            peaks.into_iter().map(|peak| peak * inv).collect()
        };
        Self {
            peaks,
            cached: Mutex::new(None),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.peaks.is_empty()
    }

    /// The loudest peak in each of `columns` equal slices, for drawing one bar per pixel.
    pub fn columns(&self, columns: usize) -> Vec<f32> {
        self.columns_cached(columns).to_vec()
    }

    /// Mean energy per bucket, re-normalised to the loudest bar with a gentle contrast curve so
    /// mastered tracks show drops, grooves and breakdowns instead of a flat ceiling wall.
    pub fn columns_cached(&self, columns: usize) -> Arc<[f32]> {
        if columns == 0 || self.peaks.is_empty() {
            return Arc::from([]);
        }
        if let Ok(guard) = self.cached.lock() {
            if let Some((cached_width, slice)) = guard.as_ref() {
                if *cached_width == columns {
                    return slice.clone();
                }
            }
        }
        let len = self.peaks.len();
        let mut computed: Vec<f32> = (0..columns)
            .map(|column| {
                let start = column * len / columns;
                let end = ((column + 1) * len / columns).max(start + 1).min(len);
                let slice = &self.peaks[start.min(len - 1)..end];
                let sum: f32 = slice.iter().copied().sum();
                sum / slice.len() as f32
            })
            .collect();
        let max = computed.iter().copied().fold(0.0_f32, f32::max);
        if max > f32::EPSILON {
            let inv = 1.0 / max;
            for bar in &mut computed {
                *bar = (*bar * inv).powf(1.5);
            }
        }
        let shared: Arc<[f32]> = Arc::from(computed);
        if let Ok(mut guard) = self.cached.lock() {
            *guard = Some((columns, shared.clone()));
        }
        shared
    }
}

/// The cached waveform for a local track, if the file has not changed since it was written.
pub fn cached(directory: &Path, track: &LibraryTrack) -> Option<Waveform> {
    let entry = cache::read_waveform(directory, &track.id, &track.path)?;
    let channel = entry.peaks.into_iter().next()?;
    Some(Waveform::from_channel(channel))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_and_buckets_peaks() {
        let waveform = Waveform::from_channel([0.1, -0.5, 0.25, 0.0]);
        assert_eq!(waveform.peaks, vec![0.2, 1.0, 0.5, 0.0]);
        let cols = waveform.columns(2);
        assert_eq!(cols.len(), 2);
        assert!((cols[0] - 1.0).abs() < 1e-6);
        assert!(cols[1] > 0.0 && cols[1] < 0.4);
        assert_eq!(waveform.columns(8).len(), 8);
    }
}
