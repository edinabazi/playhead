//! Text formatting shared by views.

/// `3:07`; minutes keep counting past an hour (`63:03`), like the renderer's `formatTime`.
pub fn duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "0:00".into();
    }
    let total = seconds.floor() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// `42 tracks · 2 hr 13 min` style summary for list headers.
pub fn long_duration(seconds: f64) -> String {
    let minutes = (seconds.max(0.0) / 60.0).round() as u64;
    let (hours, minutes) = (minutes / 60, minutes % 60);
    match (hours, minutes) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} hr"),
        (h, m) => format!("{h} hr {m} min"),
    }
}

/// `1 track`, `12 tracks`.
pub fn count(count: u64, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_durations() {
        assert_eq!(duration(187.4), "3:07");
        assert_eq!(duration(3783.0), "63:03");
        assert_eq!(long_duration(8000.0), "2 hr 13 min");
        assert_eq!(count(1, "track", "tracks"), "1 track");
    }
}

/// The player's info line (`Player.tsx`): format, bit rate and BPM, e.g. `WAV · 1411 kbps · 140 BPM`.
pub fn track_info(track: &crate::records::LibraryTrack) -> Vec<String> {
    let mut parts = Vec::new();
    if track.is_soundcloud() {
        if track.bpm.is_none_or(|bpm| bpm == 0.0) {
            parts.push("Sourced from SoundCloud".to_string());
        }
    } else {
        let extension = track
            .file_name
            .rsplit_once('.')
            .map(|(_, ext)| ext)
            .unwrap_or("");
        let format = if extension.is_empty() {
            track.audio_format.as_deref().unwrap_or("")
        } else {
            extension
        };
        if !format.is_empty() {
            parts.push(format.to_uppercase());
        }
    }
    if let Some(rate) = track.bit_rate.filter(|rate| *rate > 0.0) {
        parts.push(format!("{} kbps", (rate / 1000.0).round()));
    }
    if let Some(bpm) = track.bpm.filter(|bpm| *bpm > 0.0) {
        parts.push(format!("{} BPM", bpm.round()));
    }
    parts
}

#[cfg(test)]
mod info_tests {
    use crate::records::LibraryTrack;

    #[test]
    fn info_line_matches_electron() {
        let track = LibraryTrack {
            file_name: "Turbo.wav".into(),
            bit_rate: Some(1_411_200.0),
            bpm: Some(140.2),
            ..Default::default()
        };
        assert_eq!(
            super::track_info(&track).join(" · "),
            "WAV · 1411 kbps · 140 BPM"
        );
    }
}
