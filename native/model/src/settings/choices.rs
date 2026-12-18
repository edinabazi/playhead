//! The fixed choices Settings offers, and the edits that need more than one field.

use super::{AppSettings, LibrarySettings};

pub const FILE_FORMATS: [(&str, &str); 11] = [
    (".mp3", "MP3"),
    (".flac", "FLAC"),
    (".wav", "WAV"),
    (".aiff", "AIFF"),
    (".aif", "AIF"),
    (".m4a", "M4A"),
    (".ogg", "OGG"),
    (".opus", "OPUS"),
    (".aac", "AAC"),
    (".dsf", "DSF"),
    (".dff", "DFF"),
];

pub const SEEK_STEPS: [(&str, f64); 4] = [("5s", 5.0), ("10s", 10.0), ("15s", 15.0), ("30s", 30.0)];
pub const VOLUME_STEPS: [(&str, f64); 3] = [("2%", 2.0), ("5%", 5.0), ("10%", 10.0)];
pub const CROSSFADE_STEPS: [(&str, f64); 5] = [
    ("Off", 0.0),
    ("2s", 2.0),
    ("4s", 4.0),
    ("6s", 6.0),
    ("8s", 8.0),
];
pub const TRANSPARENCY_RANGE: (f64, f64) = (75.0, 100.0);

/// Turns a format on or off, keeping the card's order; the last one stays on.
pub fn toggle_extension(library: &mut LibrarySettings, extension: &str) {
    let enabled = &library.enabled_audio_extensions;
    let on = enabled.iter().any(|value| value == extension);
    if on && enabled.len() == 1 {
        return;
    }
    let keep = |candidate: &str| {
        if candidate == extension {
            !on
        } else {
            enabled.iter().any(|value| value == candidate)
        }
    };
    library.enabled_audio_extensions = FILE_FORMATS
        .iter()
        .filter(|(candidate, _)| keep(candidate))
        .map(|(candidate, _)| candidate.to_string())
        .collect();
}

/// Turning off "Remember playback position" forgets the positions already kept.
pub fn set_remember_positions(settings: &mut AppSettings, on: bool) {
    settings.playback.remember_track_positions = on;
    if !on {
        settings.session.track_positions.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggling_a_format_keeps_card_order_and_never_empties() {
        let mut library = LibrarySettings {
            enabled_audio_extensions: vec![".flac".into()],
            ..LibrarySettings::default()
        };
        toggle_extension(&mut library, ".flac");
        assert_eq!(library.enabled_audio_extensions, vec![".flac"]);
        toggle_extension(&mut library, ".aac");
        toggle_extension(&mut library, ".mp3");
        assert_eq!(library.enabled_audio_extensions, vec![".mp3", ".flac", ".aac"]);
    }

    #[test]
    fn turning_off_remember_positions_clears_them() {
        let mut settings = AppSettings::default();
        settings.playback.remember_track_positions = true;
        settings.session.track_positions.insert("track-1".into(), 42.0);
        set_remember_positions(&mut settings, false);
        assert!(!settings.playback.remember_track_positions);
        assert!(settings.session.track_positions.is_empty());
    }
}
