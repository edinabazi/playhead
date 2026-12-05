//! Background analysis (waveform, BPM and key) and applying it to the library, as `App.tsx`
//! does. One decode serves every part a track still needs; the results go to Electron's caches.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use playhead_core::analysis::{self as core, AnalysisOptions, MusicalKey};
use playhead_core::cache::{self, BpmEntry, WAVEFORM_MAX_BYTES};

use crate::records::LibraryTrack;
use crate::shell::{LibraryShell, ShellKey};
use crate::waveform::{self, Waveform};

/// Where the shared caches live (`DataPaths::waveforms` and `DataPaths::bpm`).
#[derive(Clone, Debug)]
pub struct CacheDirs {
    pub waveforms: PathBuf,
    pub bpm: PathBuf,
}

/// What to work out for a track.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wanted {
    pub waveform: bool,
    pub bpm: bool,
    pub key: bool,
    pub loudness: bool,
}

#[derive(Debug, Default)]
pub struct Analysed {
    pub waveform: Option<Waveform>,
    /// The waveform was decoded now rather than read from the cache, so the player reveals it
    /// (`shouldAnimateWaveform`).
    pub waveform_decoded: bool,
    pub bpm: Option<u32>,
    /// Formatted like the Key column: "8A · Am".
    pub key: Option<String>,
    /// Integrated loudness in LUFS, for volume normalisation.
    pub loudness_db: Option<f64>,
}

/// `formatMusicalKey` in `key-detection.ts`.
pub fn format_key(key: &MusicalKey) -> String {
    format!("{} · {}", key.camelot, key.name)
}

/// Whether "Analyze missing audio data" has anything to do for a local track.
/// Uses lightweight header-only validation without decoding peaks or touching cache mtimes.
pub fn missing(dirs: &CacheDirs, track: &LibraryTrack) -> bool {
    if track.is_remote() {
        return false;
    }
    let known = track.file_size.zip(track.file_modified_at);
    if !cache::has_valid_waveform(&dirs.waveforms, &track.id, &track.path, known) {
        return true;
    }
    needs_bpm(track) && !cache::has_valid_bpm(&dirs.bpm, &track.id, &track.path, known)
}

/// Reads what the caches have and decodes the file once for the rest. Fails when the file cannot
/// be decoded; a BPM that cannot be detected is left `None`.
pub fn run(
    dirs: &CacheDirs,
    track: &LibraryTrack,
    wanted: Wanted,
    cancel: &AtomicBool,
) -> Result<Analysed, String> {
    let mut out = Analysed::default();
    if wanted.waveform {
        out.waveform = waveform::cached(&dirs.waveforms, track);
    }
    if wanted.bpm {
        out.bpm = cache::read_bpm(&dirs.bpm, &track.id, &track.path)
            .map(|entry| entry.bpm.round() as u32);
    }
    if wanted.loudness {
        out.loudness_db = cache::read_loudness(&dirs.bpm, &track.id, &track.path);
    }
    let options = AnalysisOptions {
        peaks: wanted.waveform && out.waveform.is_none(),
        bpm: wanted.bpm && out.bpm.is_none(),
        key: wanted.key,
        loudness: wanted.loudness && out.loudness_db.is_none(),
        fallback_duration: track.duration,
    };
    if !options.peaks && !options.bpm && !options.key && !options.loudness {
        return Ok(out);
    }
    let result = core::analyze_file(Path::new(&track.path), options, cancel)
        .map_err(|error| error.to_string())?;
    if let Some(peaks) = result.peaks.filter(|_| options.peaks) {
        let channel: Vec<f64> = peaks.into_iter().map(f64::from).collect();
        let written = cache::write_waveform(
            &dirs.waveforms,
            &track.id,
            &track.path,
            result.duration,
            std::slice::from_ref(&channel),
            WAVEFORM_MAX_BYTES,
        );
        if let Err(error) = written {
            log::warn!("could not cache the waveform of {}: {error}", track.path);
        }
        out.waveform = Some(Waveform::from_channel(channel));
        out.waveform_decoded = true;
    }
    if let Some(bpm) = result.bpm.filter(|bpm| options.bpm && *bpm > 0) {
        let entry = BpmEntry {
            bpm: f64::from(bpm),
            tempo: result
                .tempo
                .filter(|tempo| *tempo > 0.0)
                .unwrap_or(f64::from(bpm)),
            analyzed_at: crate::actions::now_iso(),
        };
        if let Err(error) = cache::write_bpm(&dirs.bpm, &track.id, &track.path, &entry) {
            log::warn!("could not cache the BPM of {}: {error}", track.path);
        }
        out.bpm = Some(bpm);
    }
    out.key = result.key.as_ref().map(format_key);
    if let Some(db) = result.loudness_db.filter(|db| db.is_finite()) {
        if let Err(error) = cache::write_loudness(&dirs.bpm, &track.id, &track.path, db) {
            log::warn!("could not cache loudness of {}: {error}", track.path);
        }
        out.loudness_db = Some(db);
    }
    Ok(out)
}

/// Tracks without ReplayGain tags benefit from cached integrated loudness measurement.
pub fn needs_loudness(track: &LibraryTrack) -> bool {
    !track.is_remote() && track.replay_gain_db.is_none()
}

/// Tracks without a tagged BPM, or with one we analysed before, get analysed.
pub fn needs_bpm(track: &LibraryTrack) -> bool {
    track.bpm.is_none_or(|bpm| bpm == 0.0) || track.bpm_source.as_deref() == Some("analysis")
}

pub fn needs_key(shell: &LibraryShell, track_id: &str) -> bool {
    !shell.track_keys.contains_key(track_id)
}

/// Stores an analysed BPM on the track. Returns whether it changed.
pub fn apply_bpm(track: &mut LibraryTrack, bpm: u32) -> bool {
    if !needs_bpm(track) || bpm == 0 {
        return false;
    }
    let value = f64::from(bpm);
    if track.bpm == Some(value) && track.bpm_source.as_deref() == Some("analysis") {
        return false;
    }
    track.bpm = Some(value);
    track.bpm_source = Some("analysis".into());
    true
}

/// Records a detected key ("8A · Am") for a track.
pub fn apply_key(shell: &mut LibraryShell, track_id: &str, key: String) -> Option<ShellKey> {
    if shell.track_keys.get(track_id) == Some(&key) {
        return None;
    }
    shell.track_keys.insert(track_id.to_string(), key);
    Some(ShellKey::TrackKeys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_read_like_the_key_column() {
        let key = core::describe_key(9, true);
        assert_eq!(format_key(&key), "8A · Am");
    }

    #[test]
    fn tagged_bpm_is_kept() {
        let mut track = LibraryTrack {
            bpm: Some(120.0),
            bpm_source: Some("metadata".into()),
            ..Default::default()
        };
        assert!(!apply_bpm(&mut track, 128));
        let mut track = LibraryTrack::default();
        assert!(apply_bpm(&mut track, 128));
        assert_eq!(track.bpm, Some(128.0));
    }
}
