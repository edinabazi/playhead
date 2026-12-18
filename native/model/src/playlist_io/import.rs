//! Reading playlist files (`parsePlaylistImportFile`): what each format says about its tracks,
//! before they are matched against the library. The DJ formats live in `dj.rs`.

use std::path::Path;

use serde_json::Value;

use super::dj;
use super::paths::{path_value, stem};
use super::{leading_number, ImportPlaylist, ImportTrack, ParsedImport, PlaylistFileError};
use crate::playlist_format::PlaylistFormat;

fn split_extinf_title(value: &str) -> (Option<String>, Option<String>) {
    let trimmed = value.trim();
    match trimmed.find(" - ") {
        Some(index) if index > 0 => (
            Some(trimmed[..index].trim().to_string()),
            Some(trimmed[index + 3..].trim().to_string()),
        ),
        _ => (None, Some(trimmed.to_string())),
    }
}

fn starts_with_ignore_case(line: &str, prefix: &str) -> bool {
    line.get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

fn parse_extinf(line: &str) -> ImportTrack {
    let rest = &line["#EXTINF:".len()..];
    let Some(comma) = rest.find(',') else {
        return ImportTrack::default();
    };
    let (artist, title) = split_extinf_title(&rest[comma + 1..]);
    ImportTrack {
        duration: leading_number(&rest[..comma]),
        artist,
        title,
        ..ImportTrack::default()
    }
}

fn m3u(file: &Path, text: &str, format: PlaylistFormat) -> ParsedImport {
    let base = file.parent();
    let mut name = stem(file);
    let mut tracks = Vec::new();
    let mut pending = ImportTrack::default();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if starts_with_ignore_case(line, "#PLAYLIST:") {
            let value = line["#PLAYLIST:".len()..].trim();
            if !value.is_empty() {
                name = value.to_string();
            }
            continue;
        }
        if starts_with_ignore_case(line, "#EXTINF:") {
            pending = parse_extinf(line);
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let track = ImportTrack {
            path: Some(path_value(line, base)),
            ..std::mem::take(&mut pending)
        };
        tracks.push(track.compact());
    }
    ParsedImport {
        format,
        playlists: vec![ImportPlaylist { name, tracks }],
        cued: Vec::new(),
    }
}

fn json_number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => leading_number(text),
        _ => None,
    }
}

fn json_track(raw: Option<&Value>) -> Option<ImportTrack> {
    let raw = raw?.as_object()?;
    let text = |key: &str| raw.get(key).and_then(Value::as_str).map(String::from);
    let (path, title, artist) = (text("path"), text("title"), text("artist"));
    if path.is_none() && title.is_none() && artist.is_none() {
        return None;
    }
    Some(
        ImportTrack {
            path,
            title,
            artist,
            album: text("album"),
            duration: json_number(raw.get("duration")),
            bpm: json_number(raw.get("bpm")),
            cues: Vec::new(),
        }
        .compact(),
    )
}

fn playlist_name(raw: &Value) -> String {
    raw.get("name")
        .and_then(Value::as_str)
        .unwrap_or("Imported Playlist")
        .to_string()
}

fn playhead_json(text: &str) -> Result<ParsedImport, PlaylistFileError> {
    let parsed: Value = serde_json::from_str(text).map_err(|_| PlaylistFileError::NotPlayhead)?;
    let parsed_playlist = parsed.get("playlist").filter(|p| !p.is_null());
    if parsed.get("schema").and_then(Value::as_str) == Some("playhead.playlist") {
        if let (Some(playlist), Some(tracks)) = (
            parsed_playlist,
            parsed.get("tracks").and_then(Value::as_array),
        ) {
            return Ok(ParsedImport {
                format: PlaylistFormat::Playhead,
                playlists: vec![ImportPlaylist {
                    name: playlist_name(playlist),
                    tracks: tracks.iter().filter_map(|t| json_track(Some(t))).collect(),
                }],
                cued: Vec::new(),
            });
        }
    }
    // A whole-library backup: playlists of track ids plus a map of tracks.
    if let (Some(playlists), Some(tracks)) = (
        parsed.get("playlists").and_then(Value::as_array),
        parsed.get("tracks").and_then(Value::as_object),
    ) {
        let playlists = playlists
            .iter()
            .filter_map(|playlist| {
                let ids = playlist.get("trackIds")?.as_array()?;
                Some(ImportPlaylist {
                    name: playlist_name(playlist),
                    tracks: ids
                        .iter()
                        .filter_map(|id| {
                            let key = match id {
                                Value::String(text) => text.clone(),
                                other => other.to_string(),
                            };
                            json_track(tracks.get(&key))
                        })
                        .collect(),
                })
            })
            .collect();
        return Ok(ParsedImport {
            format: PlaylistFormat::Playhead,
            playlists,
            cued: Vec::new(),
        });
    }
    Err(PlaylistFileError::NotPlayhead)
}

fn contains_tag(text: &str, name: &str) -> bool {
    let lower = text.to_lowercase();
    let open = format!("<{}", name.to_lowercase());
    lower.match_indices(&open).any(|(index, _)| {
        lower[index + open.len()..]
            .chars()
            .next()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
    })
}

/// Reads a playlist file, choosing the format by extension, then by content.
pub fn parse_import(file: &Path, bytes: &[u8]) -> Result<ParsedImport, PlaylistFileError> {
    let extension = file
        .extension()
        .map(|ext| ext.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if extension == "crate" {
        return Ok(dj::serato(file, bytes));
    }
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if extension == "json" || text.trim_start().starts_with('{') {
        return playhead_json(text);
    }
    if extension == "nml" || contains_tag(text, "NML") {
        return Ok(dj::traktor(file, text));
    }
    if extension == "xml" || contains_tag(text, "DJ_PLAYLISTS") {
        return Ok(dj::rekordbox(file, text));
    }
    match extension.as_str() {
        "m3u" => Ok(m3u(file, text, PlaylistFormat::M3u)),
        "m3u8" => Ok(m3u(file, text, PlaylistFormat::M3u8)),
        _ => Err(PlaylistFileError::Unsupported),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playlist_io::build_export;
    use crate::records::{LibraryPlaylist, LibraryTrack};

    #[test]
    fn m3u_reads_names_extinf_and_relative_paths() {
        let text = "#EXTM3U\n#PLAYLIST:Warmup\n#EXTINF:242,Alix Perez - Coco\n../Coco.flac\n\
                    file:///m/My%20Song.mp3\n";
        let parsed = parse_import(Path::new("/m/lists/set.m3u8"), text.as_bytes()).expect("m3u");
        assert_eq!(parsed.format, PlaylistFormat::M3u8);
        let playlist = &parsed.playlists[0];
        assert_eq!(playlist.name, "Warmup");
        assert_eq!(playlist.tracks[0].path.as_deref(), Some("/m/Coco.flac"));
        assert_eq!(playlist.tracks[0].artist.as_deref(), Some("Alix Perez"));
        assert_eq!(playlist.tracks[0].duration, Some(242.0));
        assert_eq!(playlist.tracks[1].path.as_deref(), Some("/m/My Song.mp3"));
        assert_eq!(playlist.tracks[1].title, None);
    }

    fn sample() -> (LibraryPlaylist, LibraryTrack) {
        let track = LibraryTrack {
            id: "a".into(),
            path: "/m/Kick & Snare.flac".into(),
            title: "Kick & Snare".into(),
            artist: "A".into(),
            album: Some("Drums".into()),
            duration: 200.5,
            bpm: Some(172.0),
            ..LibraryTrack::default()
        };
        let playlist = LibraryPlaylist {
            id: "p".into(),
            name: "Set".into(),
            track_ids: vec!["a".into()],
            ..LibraryPlaylist::default()
        };
        (playlist, track)
    }

    #[test]
    fn dj_formats_read_back_what_they_write() {
        let (playlist, track) = sample();
        for (format, file) in [
            (PlaylistFormat::Rekordbox, "/x/set.xml"),
            (PlaylistFormat::Traktor, "/x/set.nml"),
            (PlaylistFormat::Playhead, "/x/set.playhead-playlist.json"),
        ] {
            let written =
                build_export(&playlist, &[&track], format, &Default::default()).expect("exports");
            let parsed = parse_import(Path::new(file), written.content.as_bytes()).expect("parses");
            assert_eq!(parsed.format, format);
            assert_eq!(parsed.playlists.len(), 1, "{format:?}");
            let read = &parsed.playlists[0];
            assert_eq!(read.name, "Set");
            assert_eq!(read.tracks.len(), 1);
            assert_eq!(read.tracks[0].path.as_deref(), Some("/m/Kick & Snare.flac"));
            assert_eq!(read.tracks[0].title.as_deref(), Some("Kick & Snare"));
            assert_eq!(read.tracks[0].bpm, Some(172.0));
        }
    }

    #[test]
    fn serato_crates_and_unknown_files() {
        let path: Vec<u8> = "Music/a.mp3"
            .encode_utf16()
            .flat_map(|unit| unit.to_be_bytes())
            .collect();
        let mut ptrk = b"ptrk".to_vec();
        ptrk.extend((path.len() as u32).to_be_bytes());
        ptrk.extend(&path);
        let mut otrk = b"otrk".to_vec();
        otrk.extend((ptrk.len() as u32).to_be_bytes());
        otrk.extend(ptrk);
        let mut crate_bytes = b"vrsn".to_vec();
        crate_bytes.extend(0u32.to_be_bytes());
        crate_bytes.extend(otrk);
        let parsed = parse_import(Path::new("/Vol/_Serato_/Subcrates/Dub.crate"), &crate_bytes)
            .expect("crate");
        assert_eq!(parsed.playlists[0].name, "Dub");
        assert_eq!(
            parsed.playlists[0].tracks[0].path.as_deref(),
            Some("/Vol/Music/a.mp3")
        );
        assert_eq!(
            parse_import(Path::new("/x/a.txt"), b"hello"),
            Err(PlaylistFileError::Unsupported)
        );
        assert_eq!(
            parse_import(Path::new("/x/a.json"), b"{\"a\":1}"),
            Err(PlaylistFileError::NotPlayhead)
        );
    }

    #[test]
    fn rekordbox_hot_cues_survive_export_and_import() {
        use crate::actions::{hot_cue_at, set_hot_cue};
        use crate::playlist_io::import_playlists;
        use crate::shell::LibraryShell;

        let (playlist, track) = sample();
        let mut ours = LibraryShell::default();
        set_hot_cue(&mut ours, &track.id, 1, 0.5);
        set_hot_cue(&mut ours, &track.id, 4, 96.125);
        let written = build_export(
            &playlist,
            &[&track],
            PlaylistFormat::Rekordbox,
            &ours.track_markers,
        )
        .expect("exports");
        let parsed =
            parse_import(Path::new("/x/set.xml"), written.content.as_bytes()).expect("parses");
        assert_eq!(parsed.cued.len(), 1);
        assert_eq!(parsed.playlists[0].tracks[0].cues.len(), 2);

        // Another library with this track: slot 1 is taken, so only cue 4 comes in.
        let mut theirs = LibraryShell::default();
        set_hot_cue(&mut theirs, &track.id, 1, 10.0);
        let (_, outcome) = import_playlists(&mut theirs, &parsed, std::slice::from_ref(&track));
        assert_eq!((outcome.cues, outcome.cued_tracks), (1, 1));
        assert_eq!(hot_cue_at(theirs.markers(&track.id), 1).unwrap().time, 10.0);
        assert_eq!(
            hot_cue_at(theirs.markers(&track.id), 4).unwrap().time,
            96.125
        );
    }
}
