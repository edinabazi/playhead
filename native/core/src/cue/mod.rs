//! Pure-Rust CUE sheet parser (`.cue`) for lossless album rips: one image file (FLAC/WAV + CUE)
//! or one file per track (EAC's "gaps appended" layout).
//!
//! Resolves backing audio file paths relative to the `.cue` file's directory, extracts disc-level
//! and per-track metadata (`TITLE`, `PERFORMER`, `REM GENRE`, `REM DATE`, `REM DISCNUMBER`), and
//! converts `INDEX MM:SS:FF` CD frames (75 frames/second) into exact start/end seconds.
//!
//! Where a track's audio lives:
//! - A track plays from its `INDEX 01` in the file in effect at that index. In EAC's multi-file
//!   layout a `FILE` line sits between a track's `INDEX 00` and `INDEX 01`; the track belongs to
//!   the new file.
//! - Its pregap (`INDEX 00` to `INDEX 01`) stays at the end of the previous track when both are
//!   in the same file, or when the pregap is in the previous track's file.
//! - The first track in a file starts at its `INDEX 00` when that is in the same file: audio
//!   before track 1 (a hidden track, or a prepended gap) plays as the start of track 1.

mod encoding;
#[cfg(test)]
mod tests;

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
    let text = encoding::decode(&bytes);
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
                // A FILE line does not end the current track: in EAC's gaps-appended layout the
                // track's INDEX 01 follows in the new file.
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
                    if let Some(file) = current_file.clone() {
                        current_track = Some(PartialTrack {
                            track_number: num,
                            title: None,
                            artist: None,
                            file,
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
                if let (Some(track), Some(file)) = (current_track.as_mut(), current_file.as_ref()) {
                    let mut parts = rest.split_whitespace();
                    let idx_num = parts.next().and_then(|s| s.parse::<u32>().ok());
                    let ts = parts.next().and_then(parse_cue_timestamp);
                    match (idx_num, ts) {
                        (Some(1), Some(secs)) => track.index01 = Some((file.clone(), secs)),
                        (Some(0), Some(secs)) => track.index00 = Some((file.clone(), secs)),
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

    let starts: Vec<(PathBuf, f64)> = partials
        .iter()
        .enumerate()
        .map(|(i, track)| {
            let first_in_file = i == 0 || partials[i - 1].audio_path() != track.audio_path();
            track.start(first_in_file)
        })
        .collect();
    partials
        .iter()
        .zip(&starts)
        .enumerate()
        .map(|(i, (p, (audio_path, start_seconds)))| {
            // The track runs to the next track's start in the same file, else to the file's end.
            let end_seconds = starts
                .get(i + 1)
                .filter(|(next_path, _)| next_path == audio_path)
                .map(|&(_, next_start)| next_start)
                .filter(|end| end > start_seconds);
            CueTrack {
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
                audio_path: audio_path.clone(),
                start_seconds: *start_seconds,
                end_seconds,
            }
        })
        .collect()
}

struct PartialTrack {
    track_number: u32,
    title: Option<String>,
    artist: Option<String>,
    /// The file in effect at the TRACK line.
    file: PathBuf,
    /// `INDEX 01` and the file in effect there.
    index01: Option<(PathBuf, f64)>,
    /// `INDEX 00` (start of the pregap) and the file in effect there.
    index00: Option<(PathBuf, f64)>,
}

impl PartialTrack {
    /// The file the track's audio is in.
    fn audio_path(&self) -> &Path {
        self.index01
            .as_ref()
            .or(self.index00.as_ref())
            .map_or(&self.file, |(path, _)| path)
    }

    /// Where the track starts: `INDEX 01`, or for the first track in its file the `INDEX 00`
    /// before it in the same file.
    fn start(&self, first_in_file: bool) -> (PathBuf, f64) {
        let audio_path = self.audio_path().to_path_buf();
        let index01 = self.index01.as_ref().map(|(_, secs)| *secs);
        let index00 = self
            .index00
            .as_ref()
            .filter(|(path, _)| *path == audio_path)
            .map(|(_, secs)| *secs);
        let start = match (index01, index00) {
            (Some(i1), Some(i0)) if first_in_file && i0 < i1 => i0,
            (Some(i1), _) => i1,
            (None, Some(i0)) => i0,
            (None, None) => 0.0,
        };
        (audio_path, start)
    }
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
        for ext in ["flac", "FLAC", "wav", "WAV", "aiff", "aif", "m4a"] {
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
