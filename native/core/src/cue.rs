//! Pure-Rust CUE sheet parser (`.cue`) for single-file lossless album rips (FLAC/WAV/APE + CUE).
//!
//! Resolves backing audio file paths relative to the `.cue` file's directory, extracts disc-level
//! and per-track metadata (`TITLE`, `PERFORMER`, `REM GENRE`, `REM DATE`, `REM DISCNUMBER`), and
//! converts `INDEX 01 MM:SS:FF` CD frames (75 frames/second) into exact start/end seconds.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct CueTrack {
    pub track_number: u32,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<i64>,
    pub disc_number: Option<u32>,
    /// Absolute path to the backing audio file (resolved relative to the `.cue` file).
    pub audio_path: PathBuf,
    /// Start offset in seconds within `audio_path` (`INDEX 01`).
    pub start_seconds: f64,
    /// End offset in seconds within `audio_path` (`None` for the final track = end of file).
    pub end_seconds: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CueSheet {
    pub cue_path: PathBuf,
    pub tracks: Vec<CueTrack>,
}

/// Parses a `.cue` file from disk, resolving its `FILE` paths relative to `cue_path`'s directory.
pub fn parse_cue_file(cue_path: &Path) -> std::io::Result<CueSheet> {
    let bytes = fs::read(cue_path)?;
    // Handle UTF-8 (with optional BOM) and fall back to Latin-1 for legacy EAC/XLD cue sheets.
    let text = match std::str::from_utf8(&bytes) {
        Ok(s) => s.trim_start_matches('\u{feff}').to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    };
    let dir = cue_path.parent().unwrap_or_else(|| Path::new("."));
    Ok(CueSheet {
        cue_path: cue_path.to_path_buf(),
        tracks: parse_cue_str(&text, dir),
    })
}

/// Parses CUE sheet contents relative to `base_dir`.
pub fn parse_cue_str(content: &str, base_dir: &Path) -> Vec<CueTrack> {
    let mut album_title: Option<String> = None;
    let mut album_artist: Option<String> = None;
    let mut genre: Option<String> = None;
    let mut year: Option<i64> = None;
    let mut disc_number: Option<u32> = None;

    let mut current_file: Option<PathBuf> = None;
    let mut current_track: Option<PartialTrack> = None;
    let mut partials: Vec<PartialTrack> = Vec::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let (keyword, rest) = split_keyword(line);
        match keyword.to_ascii_uppercase().as_str() {
            "REM" => {
                let (rem_key, rem_val) = split_keyword(rest);
                let val = unquote(rem_val);
                match rem_key.to_ascii_uppercase().as_str() {
                    "GENRE" if !val.is_empty() => genre = Some(val),
                    "DATE" => {
                        if let Some(y) = parse_year(&val) {
                            year = Some(y);
                        }
                    }
                    "DISCNUMBER" => {
                        if let Ok(n) = val.parse::<u32>() {
                            if n > 0 {
                                disc_number = Some(n);
                            }
                        }
                    }
                    _ => {}
                }
            }
            "FILE" => {
                if let Some(track) = current_track.take() {
                    partials.push(track);
                }
                if let Some(filename) = parse_file_argument(rest) {
                    current_file = Some(resolve_file_path(base_dir, &filename));
                }
            }
            "TRACK" => {
                if let Some(track) = current_track.take() {
                    partials.push(track);
                }
                let mut parts = rest.split_whitespace();
                let num = parts.next().and_then(|s| s.parse::<u32>().ok());
                let kind = parts.next().unwrap_or("");
                if let (Some(num), true) = (num, kind.eq_ignore_ascii_case("AUDIO")) {
                    if let Some(audio_path) = current_file.clone() {
                        current_track = Some(PartialTrack {
                            track_number: num,
                            title: None,
                            artist: None,
                            audio_path,
                            index01: None,
                            index00: None,
                        });
                    }
                }
            }
            "TITLE" => {
                let val = unquote(rest);
                if !val.is_empty() {
                    if let Some(track) = current_track.as_mut() {
                        track.title = Some(val);
                    } else {
                        album_title = Some(val);
                    }
                }
            }
            "PERFORMER" => {
                let val = unquote(rest);
                if !val.is_empty() {
                    if let Some(track) = current_track.as_mut() {
                        track.artist = Some(val);
                    } else {
                        album_artist = Some(val);
                    }
                }
            }
            "INDEX" => {
                if let Some(track) = current_track.as_mut() {
                    let mut parts = rest.split_whitespace();
                    let idx_num = parts.next().and_then(|s| s.parse::<u32>().ok());
                    let ts = parts.next().and_then(parse_cue_timestamp);
                    match (idx_num, ts) {
                        (Some(1), Some(secs)) => track.index01 = Some(secs),
                        (Some(0), Some(secs)) => track.index00 = Some(secs),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(track) = current_track.take() {
        partials.push(track);
    }

    // Resolve each track's start & end seconds (end = next track's INDEX 01 in the same file).
    let mut tracks = Vec::with_capacity(partials.len());
    for i in 0..partials.len() {
        let p = &partials[i];
        let start_seconds = p.index01.or(p.index00).unwrap_or(0.0);
        let end_seconds = partials.get(i + 1).and_then(|next| {
            if next.audio_path == p.audio_path {
                next.index01.or(next.index00).filter(|&end| end > start_seconds)
            } else {
                None
            }
        });
        tracks.push(CueTrack {
            track_number: p.track_number,
            title: p
                .title
                .clone()
                .unwrap_or_else(|| format!("Track {:02}", p.track_number)),
            artist: p.artist.clone().or_else(|| album_artist.clone()),
            album: album_title.clone(),
            album_artist: album_artist.clone(),
            genre: genre.clone(),
            year,
            disc_number,
            audio_path: p.audio_path.clone(),
            start_seconds,
            end_seconds,
        });
    }
    tracks
}

struct PartialTrack {
    track_number: u32,
    title: Option<String>,
    artist: Option<String>,
    audio_path: PathBuf,
    index01: Option<f64>,
    index00: Option<f64>,
}

fn split_keyword(line: &str) -> (&str, &str) {
    match line.find(char::is_whitespace) {
        Some(idx) => (&line[..idx], line[idx..].trim()),
        None => (line, ""),
    }
}

fn unquote(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed[1..trimmed.len() - 1].trim().to_string()
    } else {
        trimmed.to_string()
    }
}

fn parse_file_argument(rest: &str) -> Option<String> {
    let trimmed = rest.trim();
    if let Some(after_open) = trimmed.strip_prefix('"') {
        let end = after_open.find('"')?;
        let name = after_open[..end].trim();
        return (!name.is_empty()).then(|| name.to_string());
    }
    // Unquoted: take everything before the last whitespace-delimited token (WAVE/MP3/BINARY).
    let name = match trimmed.rfind(char::is_whitespace) {
        Some(idx) => trimmed[..idx].trim(),
        None => trimmed,
    };
    (!name.is_empty()).then(|| name.to_string())
}

fn resolve_file_path(base_dir: &Path, raw: &str) -> PathBuf {
    let direct = base_dir.join(raw);
    if direct.is_file() {
        return direct;
    }
    // Many CUE sheets created by EAC reference `.wav` even after the user compressed it to `.flac`
    // or `.m4a`. If the exact filename doesn't exist, check common lossless siblings with the same stem.
    if let Some(stem) = Path::new(raw).file_stem() {
        for ext in ["flac", "FLAC", "wav", "WAV", "aiff", "aif", "m4a", "wv", "ape"] {
            let candidate = base_dir.join(format!("{}.{ext}", stem.to_string_lossy()));
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    direct
}

/// Parses `MM:SS:FF` (minutes, seconds, CD frames at 75 fps) into exact seconds.
pub fn parse_cue_timestamp(raw: &str) -> Option<f64> {
    let mut parts = raw.trim().split(':');
    let mins: u64 = parts.next()?.parse().ok()?;
    let secs: u64 = parts.next()?.parse().ok()?;
    let frames: u64 = parts.next()?.parse().ok()?;
    Some((mins * 60 + secs) as f64 + frames as f64 / 75.0)
}

fn parse_year(raw: &str) -> Option<i64> {
    let digits: String = raw.chars().take(4).collect();
    if digits.len() == 4 && digits.chars().all(|c| c.is_ascii_digit()) {
        digits.parse().ok()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_eac_cue_sheet_with_timestamps_and_metadata() {
        let cue = r#"
REM GENRE "Electronic"
REM DATE 1998
REM DISCNUMBER 1
PERFORMER "Boards of Canada"
TITLE "Music Has the Right to Children"
FILE "Boards of Canada - MHTRTC.flac" WAVE
  TRACK 01 AUDIO
    TITLE "Wildlife Analysis"
    PERFORMER "Boards of Canada"
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    TITLE "An Eagle in Your Mind"
    INDEX 00 01:15:00
    INDEX 01 01:17:37
  TRACK 03 AUDIO
    TITLE "The Color of the Fire"
    PERFORMER "BoC"
    INDEX 01 07:41:00
"#;
        let tracks = parse_cue_str(cue, Path::new("/music/boc"));
        assert_eq!(tracks.len(), 3);

        assert_eq!(tracks[0].track_number, 1);
        assert_eq!(tracks[0].title, "Wildlife Analysis");
        assert_eq!(tracks[0].artist.as_deref(), Some("Boards of Canada"));
        assert_eq!(tracks[0].album.as_deref(), Some("Music Has the Right to Children"));
        assert_eq!(tracks[0].genre.as_deref(), Some("Electronic"));
        assert_eq!(tracks[0].year, Some(1998));
        assert_eq!(tracks[0].disc_number, Some(1));
        assert_eq!(tracks[0].start_seconds, 0.0);
        assert!((tracks[0].end_seconds.unwrap() - (77.0 + 37.0 / 75.0)).abs() < 1e-9);

        assert_eq!(tracks[1].track_number, 2);
        assert_eq!(tracks[1].artist.as_deref(), Some("Boards of Canada")); // inherited
        assert!((tracks[1].start_seconds - (77.0 + 37.0 / 75.0)).abs() < 1e-9);
        assert!((tracks[1].end_seconds.unwrap() - 461.0).abs() < 1e-9);

        assert_eq!(tracks[2].track_number, 3);
        assert_eq!(tracks[2].artist.as_deref(), Some("BoC"));
        assert_eq!(tracks[2].start_seconds, 461.0);
        assert_eq!(tracks[2].end_seconds, None);
    }

    #[test]
    fn converts_cd_frames_at_75_fps() {
        assert_eq!(parse_cue_timestamp("00:00:00"), Some(0.0));
        assert!((parse_cue_timestamp("02:30:37").unwrap() - (150.0 + 37.0 / 75.0)).abs() < 1e-9);
    }
}
