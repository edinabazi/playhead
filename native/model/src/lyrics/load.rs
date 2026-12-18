//! Finding a track's lyrics as `main/lyrics/lyrics.ts` does: a file the user chose, else an `.lrc`
//! with the track's name beside it, else lyrics embedded in the tags. Chosen files are remembered
//! in Electron's `lyrics-files.json`.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use playhead_core::artwork::write_atomically;
use playhead_core::tags::{read_embedded_lyrics, EmbeddedLyricsData, TagReadError};

use super::{normalize_timed, parse_lyrics, LyricLine, Lyrics, TOO_BIG};

const NOT_LRC: &str = "Choose an .lrc lyrics file.";
const NO_LYRICS: &str = "This file doesn't contain any readable lyrics.";
const BAD_ENCODING: &str = "Save this lyrics file as UTF-8 or UTF-16 and try again.";
const MOVED: &str =
    "This lyrics file has moved or been removed. Choose it again or use automatic lyrics.";
const UNREADABLE: &str =
    "Couldn't read this lyrics file. Check its permissions or choose another file.";
/// What the panel says when the track itself cannot be read (`use-track-lyrics.ts`).
pub const LOAD_FAILED: &str =
    "Couldn't load lyrics. Check that the audio file is still available, then try again.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LyricsSource {
    File,
    Embedded,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackLyrics {
    pub lyrics: Option<Lyrics>,
    pub source: Option<LyricsSource>,
    pub file_name: Option<String>,
    /// The file was chosen by the user rather than found beside the track.
    pub custom: bool,
    pub error: Option<String>,
}

pub fn sidecar_name(audio_path: &Path) -> String {
    let stem = audio_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{stem}.lrc")
}

/// A lyrics file problem: a reason to show as is, or the file system's error.
enum FileError {
    Invalid(String),
    Io(std::io::Error),
}

fn decode(bytes: &[u8]) -> Option<String> {
    let utf16 = |rest: &[u8], little: bool| {
        let (pairs, odd) = rest.as_chunks::<2>();
        if !odd.is_empty() {
            return None;
        }
        let units = pairs.iter().map(|pair| {
            if little {
                u16::from_le_bytes(*pair)
            } else {
                u16::from_be_bytes(*pair)
            }
        });
        char::decode_utf16(units)
            .collect::<Result<String, _>>()
            .ok()
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => utf16(rest, true),
        [0xfe, 0xff, rest @ ..] => utf16(rest, false),
        _ => {
            let text = std::str::from_utf8(bytes).ok()?;
            Some(text.strip_prefix('\u{feff}').unwrap_or(text).to_string())
        }
    }
}

fn read_file(path: &Path) -> Result<Lyrics, FileError> {
    let is_lrc = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("lrc"));
    if !is_lrc {
        return Err(FileError::Invalid(NOT_LRC.into()));
    }
    let info = std::fs::metadata(path).map_err(FileError::Io)?;
    if !info.is_file() || info.len() > 1024 * 1024 {
        return Err(FileError::Invalid(TOO_BIG.into()));
    }
    let bytes = std::fs::read(path).map_err(FileError::Io)?;
    let text = decode(&bytes).ok_or_else(|| FileError::Invalid(BAD_ENCODING.into()))?;
    parse_lyrics(&text)
        .map_err(FileError::Invalid)?
        .ok_or_else(|| FileError::Invalid(NO_LYRICS.into()))
}

/// Reads a chosen `.lrc` file, with the message to show when it cannot be used.
pub fn read_lyrics_file(path: &Path) -> Result<Lyrics, String> {
    read_file(path).map_err(|error| match error {
        FileError::Invalid(message) => message,
        FileError::Io(_) => "Couldn't open that lyrics file. Check that it's available and try \
                             again."
            .into(),
    })
}

fn embedded(data: EmbeddedLyricsData) -> Option<Lyrics> {
    let mut candidates: Vec<Lyrics> = data
        .text_lyrics
        .iter()
        .filter_map(|text| parse_lyrics(text).ok().flatten())
        .collect();
    if let Some(synced) = candidates.iter().position(|lyrics| lyrics.synced) {
        return Some(candidates.swap_remove(synced));
    }
    for tag in data.sync_lyrics {
        if tag.time_stamp_format == 2 && !tag.lines.is_empty() {
            let lines = tag
                .lines
                .iter()
                .map(|line| LyricLine {
                    time: Some(f64::from(line.timestamp) / 1000.0),
                    text: line.text.trim().to_string(),
                })
                .collect();
            let parsed = normalize_timed(lines);
            if parsed.lines.iter().any(|line| !line.text.is_empty()) {
                candidates.push(parsed);
            }
        } else {
            // MPEG-frame stamps are not milliseconds; show the text without them.
            let text: Vec<&str> = tag.lines.iter().map(|line| line.text.as_str()).collect();
            if let Ok(Some(parsed)) = parse_lyrics(&text.join("\n")) {
                candidates.push(parsed);
            }
        }
    }
    let synced = candidates
        .iter()
        .position(|lyrics| lyrics.synced)
        .unwrap_or(0);
    (!candidates.is_empty()).then(|| candidates.swap_remove(synced))
}

fn find_sidecar(audio_path: &Path) -> Result<Option<PathBuf>, String> {
    let directory = audio_path.parent().unwrap_or(Path::new("/"));
    let name = sidecar_name(audio_path);
    let lower = name.to_lowercase();
    let files: Vec<String> = std::fs::read_dir(directory)
        .map_err(|_| LOAD_FAILED.to_string())?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    let found = files
        .iter()
        .find(|file| **file == name)
        .or_else(|| files.iter().find(|file| file.to_lowercase() == lower));
    Ok(found.map(|file| directory.join(file)))
}

/// `loadTrackLyrics`. `Err` carries the panel's message when the track cannot be read at all.
pub fn load_track_lyrics(audio_path: &Path, chosen: Option<&Path>) -> Result<TrackLyrics, String> {
    let file = match chosen {
        Some(path) => Some(path.to_path_buf()),
        None => find_sidecar(audio_path)?,
    };
    if let Some(path) = file {
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let custom = chosen.is_some();
        return Ok(match read_file(&path) {
            Ok(lyrics) => TrackLyrics {
                lyrics: Some(lyrics),
                source: Some(LyricsSource::File),
                file_name,
                custom,
                error: None,
            },
            Err(error) => TrackLyrics {
                lyrics: None,
                source: Some(LyricsSource::File),
                file_name,
                custom,
                error: Some(match error {
                    FileError::Io(io) if io.kind() == ErrorKind::NotFound => MOVED.into(),
                    FileError::Io(_) => UNREADABLE.into(),
                    FileError::Invalid(message) => message,
                }),
            },
        });
    }
    let lyrics = match read_embedded_lyrics(audio_path) {
        Ok(data) => embedded(data),
        Err(TagReadError::Io { .. }) => return Err(LOAD_FAILED.into()),
        Err(TagReadError::Format(_)) => None,
    };
    Ok(TrackLyrics {
        source: lyrics.as_ref().map(|_| LyricsSource::Embedded),
        lyrics,
        ..TrackLyrics::default()
    })
}

/// Chosen lyrics files by track id.
pub fn read_selections(path: &Path) -> BTreeMap<String, PathBuf> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Remembers (or with `None`, forgets) the lyrics file chosen for a track.
pub fn write_selection(path: &Path, track_id: &str, file: Option<&Path>) -> std::io::Result<()> {
    let mut files = read_selections(path);
    match file {
        Some(file) => {
            let absolute = std::path::absolute(file)?;
            files.insert(track_id.to_string(), absolute);
        }
        None => {
            files.remove(track_id);
        }
    }
    let json = serde_json::to_string(&files).map_err(std::io::Error::other)?;
    write_atomically(path, json.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_sidecar_and_remembers_choices() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let audio = dir.path().join("Song.mp3");
        std::fs::write(&audio, b"not audio")?;
        std::fs::write(dir.path().join("song.LRC"), "[00:01]Hi")?;
        let found = load_track_lyrics(&audio, None).unwrap_or_default();
        assert_eq!(found.source, Some(LyricsSource::File));
        assert_eq!(found.file_name.as_deref(), Some("song.LRC"));
        assert!(!found.custom);

        let missing = dir.path().join("gone.lrc");
        let chosen = load_track_lyrics(&audio, Some(&missing)).unwrap_or_default();
        assert_eq!(chosen.error.as_deref(), Some(MOVED));

        let store = dir.path().join("lyrics-files.json");
        write_selection(&store, "t1", Some(&missing))?;
        assert_eq!(read_selections(&store).get("t1"), Some(&missing));
        write_selection(&store, "t1", None)?;
        assert!(read_selections(&store).is_empty());
        Ok(())
    }

    #[test]
    fn decodes_utf16_with_a_bom() {
        let mut bytes = vec![0xff, 0xfe];
        bytes.extend("[00:01]Hi".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(decode(&bytes).as_deref(), Some("[00:01]Hi"));
        assert_eq!(decode(&[0xff, 0xfe, 0x41]), None);
    }
}
