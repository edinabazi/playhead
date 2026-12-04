//! Applying background analysis (BPM and key) to the library, as `App.tsx` does.

use crate::records::LibraryTrack;
use crate::shell::{LibraryShell, ShellKey};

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
