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

/// The Duplicate tracks dialog's description.
pub fn duplicates_summary(groups: usize, copies: usize, can_trash: bool) -> String {
    if groups == 0 {
        return "No duplicates found. Tracks match when artist, title and length agree.".into();
    }
    let found = format!(
        "{groups} {} copies ({copies} extra {}).",
        if groups == 1 { "track has" } else { "tracks have" },
        if copies == 1 { "file" } else { "files" },
    );
    if can_trash {
        format!("{found} The best copy is listed first. A copy you move to the Trash leaves the library too.")
    } else {
        format!("{found} The best copy is listed first.")
    }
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

    #[test]
    fn describes_duplicates() {
        assert_eq!(
            duplicates_summary(1, 2, false),
            "1 track has copies (2 extra files). The best copy is listed first."
        );
        assert!(duplicates_summary(2, 2, true).ends_with("leaves the library too."));
        assert!(duplicates_summary(0, 0, true).starts_with("No duplicates"));
    }
}

/// Formats a sample rate concisely: `44.1 kHz`, `96 kHz`, `2.8 MHz` (for DSD).
pub fn sample_rate(hz: f64) -> String {
    if hz >= 1_000_000.0 {
        format!("{:.1} MHz", hz / 1_000_000.0)
    } else {
        let khz = hz / 1000.0;
        if (khz - khz.round()).abs() < 0.05 {
            format!("{} kHz", khz.round() as u32)
        } else {
            format!("{khz:.1} kHz")
        }
    }
}

/// The player's info line (`Player.tsx`): format, bit depth / sample rate (when lossless/hi-res),
/// bit rate and BPM, e.g. `FLAC · 24-bit / 96 kHz · 2840 kbps · 128 BPM`.
/// Tempos read in `bpm_range` (Settings › DJ).
pub fn track_info(
    track: &crate::records::LibraryTrack,
    bpm_range: crate::settings::BpmRange,
) -> Vec<String> {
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
        let format = if extension.is_empty()
            || track
                .audio_format
                .as_deref()
                .is_some_and(|f| f.starts_with("DSD"))
        {
            track.audio_format.as_deref().unwrap_or("")
        } else {
            extension
        };
        if !format.is_empty() {
            parts.push(format.to_uppercase());
        }
    }
    match (
        track.bit_depth.filter(|&b| b > 0),
        track.sample_rate.filter(|&r| r > 0.0),
    ) {
        (Some(1), Some(sr)) => parts.push(sample_rate(sr)),
        (Some(bits), Some(sr)) => parts.push(format!("{bits}-bit / {}", sample_rate(sr))),
        (None, Some(sr)) if sr >= 88_200.0 => parts.push(sample_rate(sr)),
        _ => {}
    }
    if let Some(rate) = track.bit_rate.filter(|rate| *rate > 0.0) {
        parts.push(format!("{} kbps", (rate / 1000.0).round()));
    }
    if let Some(bpm) = track.bpm.filter(|bpm| *bpm > 0.0) {
        parts.push(format!("{} BPM", bpm_range.fold(bpm).round()));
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
            super::track_info(&track, crate::settings::BpmRange::AsDetected).join(" · "),
            "WAV · 1411 kbps · 140 BPM"
        );

        let hires = LibraryTrack {
            file_name: "Track.flac".into(),
            bit_depth: Some(24),
            sample_rate: Some(96_000.0),
            bit_rate: Some(2_840_000.0),
            ..Default::default()
        };
        assert_eq!(
            super::track_info(&hires, crate::settings::BpmRange::AsDetected).join(" · "),
            "FLAC · 24-bit / 96 kHz · 2840 kbps"
        );

        let dsd = LibraryTrack {
            file_name: "Album.dsf".into(),
            audio_format: Some("DSD64".into()),
            bit_depth: Some(1),
            sample_rate: Some(2_822_400.0),
            ..Default::default()
        };
        assert_eq!(
            super::track_info(&dsd, crate::settings::BpmRange::AsDetected).join(" · "),
            "DSD64 · 2.8 MHz"
        );
    }
}
