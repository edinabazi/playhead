//! Playlist files in and out (`playlist-export.ts`, and `importPlaylist` in `App.tsx`): M3U,
//! M3U8, Playhead JSON, rekordbox XML and Traktor NML both ways, Serato crates in only.

mod cues;
mod dj;
mod djay;
mod export;
mod import;
mod matching;
mod paths;
mod xml;

pub use cues::ImportCue;
pub use djay::parse_djay_library;
pub use export::{build_export, export_file_name, ExportResult, Markers};
pub use import::parse_import;
pub use matching::{import_playlists, ImportOutcome};

use crate::playlist_format::PlaylistFormat;

/// One track as a playlist file describes it; any field may be missing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportTrack {
    pub path: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration: Option<f64>,
    pub bpm: Option<f64>,
    /// Hot cues the file stores for this track (rekordbox XML, djay Pro).
    pub cues: Vec<ImportCue>,
}

impl ImportTrack {
    /// `compactTrack`: empty strings count as missing.
    fn compact(mut self) -> Self {
        for field in [
            &mut self.path,
            &mut self.title,
            &mut self.artist,
            &mut self.album,
        ] {
            if field.as_deref() == Some("") {
                *field = None;
            }
        }
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportPlaylist {
    pub name: String,
    pub tracks: Vec<ImportTrack>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedImport {
    pub format: PlaylistFormat,
    pub playlists: Vec<ImportPlaylist>,
    /// Every track in the file's collection that has hot cues, in or out of a playlist.
    pub cued: Vec<ImportTrack>,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum PlaylistFileError {
    #[error("That JSON file is not a Playhead playlist.")]
    NotPlayhead,
    #[error("Unsupported playlist file format.")]
    Unsupported,
    #[error("This playlist has no local tracks to export.")]
    NoLocalTracks,
}

/// The open dialog's filters, as Electron lists them.
pub const IMPORT_EXTENSIONS: [&str; 6] = ["m3u", "m3u8", "json", "xml", "nml", "crate"];

/// `parseFloat` for attribute values: a leading number, or nothing.
fn leading_number(value: &str) -> Option<f64> {
    let trimmed = value.trim_start();
    let mut end = 0;
    let mut seen_dot = false;
    let mut seen_digit = false;
    for (index, character) in trimmed.char_indices() {
        let ok = match character {
            '0'..='9' => {
                seen_digit = true;
                true
            }
            '.' if !seen_dot => {
                seen_dot = true;
                true
            }
            '-' | '+' if index == 0 => true,
            _ => false,
        };
        if !ok {
            break;
        }
        end = index + character.len_utf8();
    }
    if !seen_digit {
        return None;
    }
    trimmed[..end].parse::<f64>().ok().filter(|n| n.is_finite())
}
