//! Text formatting shared by views.

pub fn file_created(ms: i64) -> Option<String> {
    let date = chrono::DateTime::from_timestamp_millis(ms)?.with_timezone(&chrono::Local);
    Some(date.format("%-d %b %Y").to_string())
}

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
/// `trash` names the place discarded copies go (the Trash, the Recycle Bin), where there is one.
pub fn duplicates_summary(groups: usize, copies: usize, trash: Option<&str>) -> String {
    if groups == 0 {
        return "No duplicates found. Tracks match when artist, title and length agree.".into();
    }
    let found = format!(
        "{groups} {} copies ({copies} extra {}).",
        if groups == 1 { "track has" } else { "tracks have" },
        if copies == 1 { "file" } else { "files" },
    );
    match trash {
        Some(trash) => format!(
            "{found} The best copy is listed first. A copy you move to the {trash} leaves the library too."
        ),
        None => format!("{found} The best copy is listed first."),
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
            duplicates_summary(1, 2, None),
            "1 track has copies (2 extra files). The best copy is listed first."
        );
        assert!(duplicates_summary(2, 2, Some("Trash")).ends_with("leaves the library too."));
        assert!(duplicates_summary(0, 0, Some("Trash")).starts_with("No duplicates"));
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

/// Extensions of lossless and uncompressed files, lower case.
pub const LOSSLESS: [&str; 8] = ["flac", "wav", "aif", "aiff", "alac", "dsf", "dff", "ape"];

/// What a part of the info line says, so a line too long for its room can drop the least
/// useful parts first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfoKind {
    /// `FLAC`, `MP3`, `DSD64`, or where a SoundCloud track came from.
    Format,
    /// `24-bit / 96 kHz`.
    Quality,
    BitRate,
    Bpm,
}

impl InfoKind {
    /// Higher goes first when the line doesn't fit. The bit rate says least once the format
    /// is known; the tempo goes before the quality, which more listeners look for.
    pub fn drop_order(self) -> u8 {
        match self {
            Self::BitRate => 3,
            Self::Bpm => 2,
            Self::Quality => 1,
            Self::Format => 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InfoPart {
    pub kind: InfoKind,
    pub text: String,
}

/// The player's info line (`Player.tsx`): format, bit depth / sample rate (when lossless/hi-res),
/// bit rate and BPM, e.g. `MP3 · 320 kbps · 128 BPM`. Lossless files leave the bit rate out:
/// enable the DJ display to include the measured rate for these too.
/// Tempos read in `bpm_range` (Settings › DJ).
pub fn track_info(
    track: &crate::records::LibraryTrack,
    dj: &crate::settings::DjSettings,
) -> Vec<InfoPart> {
    let mut parts = Vec::new();
    let mut push = |kind, text: String| parts.push(InfoPart { kind, text });
    let extension = track
        .file_name
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .unwrap_or("");
    if track.is_soundcloud() {
        if track.bpm.is_none_or(|bpm| bpm == 0.0) {
            push(InfoKind::Format, "Sourced from SoundCloud".to_string());
        }
    } else {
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
            push(InfoKind::Format, format.to_uppercase());
        }
    }
    let bit_depth = track.bit_depth.filter(|&b| b > 0);
    match (bit_depth, track.sample_rate.filter(|&r| r > 0.0)) {
        (Some(1), Some(sr)) => push(InfoKind::Quality, sample_rate(sr)),
        (Some(bits), Some(sr)) => push(InfoKind::Quality, format!("{bits}-bit / {}", sample_rate(sr))),
        (None, Some(sr)) if sr >= 88_200.0 => push(InfoKind::Quality, sample_rate(sr)),
        _ => {}
    }
    // Lossy formats carry no bit depth; lossless ones do, or are known by their extension.
    let lossless = bit_depth.is_some() || LOSSLESS.contains(&extension.to_ascii_lowercase().as_str());
    if let Some(rate) = track.bit_rate.filter(|rate| *rate > 0.0 && (!lossless || dj.keep_bitrate_and_bpm)) {
        push(InfoKind::BitRate, format!("{} kbps", (rate / 1000.0).round()));
    }
    if let Some(bpm) = track.bpm.filter(|bpm| *bpm > 0.0) {
        push(InfoKind::Bpm, format!("{} BPM", dj.bpm_range.fold(bpm).round()));
    }
    parts
}

/// The parts as one line, joined the way the player shows them.
pub fn join_info(parts: &[InfoPart]) -> String {
    parts.iter().map(|part| part.text.as_str()).collect::<Vec<_>>().join(" · ")
}

#[cfg(test)]
mod info_tests {
    use crate::records::LibraryTrack;

    #[test]
    fn pinned_bitrate_follows_the_current_track() {
        let dj = crate::settings::DjSettings {
            keep_bitrate_and_bpm: true,
            ..Default::default()
        };
        let mut track = LibraryTrack {
            file_name: "Тест.flac".into(),
            bit_rate: Some(902_000.0),
            bpm: Some(128.0),
            ..Default::default()
        };
        let line = |track: &LibraryTrack| super::join_info(&super::track_info(track, &dj));
        assert_eq!(line(&track), "FLAC · 902 kbps · 128 BPM");
        track.bit_rate = None;
        assert_eq!(line(&track), "FLAC · 128 BPM");
    }

    #[test]
    fn info_line_reads_like_electron_without_lossless_bit_rates() {
        let track = LibraryTrack {
            file_name: "Turbo.wav".into(),
            bit_rate: Some(1_411_200.0),
            bpm: Some(140.2),
            ..Default::default()
        };
        assert_eq!(super::join_info(&super::track_info(&track, &Default::default())), "WAV · 140 BPM");

        let mp3 = LibraryTrack {
            file_name: "Song.mp3".into(),
            sample_rate: Some(44_100.0),
            bit_rate: Some(320_000.0),
            bpm: Some(128.0),
            ..Default::default()
        };
        assert_eq!(super::join_info(&super::track_info(&mp3, &Default::default())), "MP3 · 320 kbps · 128 BPM");

        let hires = LibraryTrack {
            file_name: "Track.flac".into(),
            bit_depth: Some(24),
            sample_rate: Some(96_000.0),
            bit_rate: Some(2_840_000.0),
            ..Default::default()
        };
        assert_eq!(super::join_info(&super::track_info(&hires, &Default::default())), "FLAC · 24-bit / 96 kHz");

        let dsd = LibraryTrack {
            file_name: "Album.dsf".into(),
            audio_format: Some("DSD64".into()),
            bit_depth: Some(1),
            sample_rate: Some(2_822_400.0),
            ..Default::default()
        };
        assert_eq!(super::join_info(&super::track_info(&dsd, &Default::default())), "DSD64 · 2.8 MHz");
    }
}
