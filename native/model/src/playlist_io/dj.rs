//! The DJ formats: rekordbox XML, Traktor NML and Serato crates.

use std::collections::HashMap;
use std::path::{Path, PathBuf, MAIN_SEPARATOR, MAIN_SEPARATOR_STR};

use super::cues::read_position_marks;
use super::paths::{normalize, path_value, stem};
use super::xml::{attribute, attributes, blocks, tags};
use super::{leading_number, ImportPlaylist, ImportTrack, ParsedImport};
use crate::playlist_format::PlaylistFormat;

pub(super) fn rekordbox(file: &Path, text: &str) -> ParsedImport {
    let base = file.parent();
    // Collection tracks with children carry their hot cues; self-closing ones have none.
    let has_identity = |attrs: &str| {
        let attrs = attributes(attrs);
        attribute(&attrs, "TrackID").is_some() || attribute(&attrs, "Location").is_some()
    };
    let mut cues_of: HashMap<String, Vec<_>> = HashMap::new();
    for (raw, body) in blocks(text, "TRACK", has_identity) {
        let cues = read_position_marks(body);
        if cues.is_empty() {
            continue;
        }
        let attrs = attributes(raw);
        for key in [attribute(&attrs, "TrackID"), attribute(&attrs, "Location")]
            .into_iter()
            .flatten()
        {
            cues_of.insert(key.to_string(), cues.clone());
        }
    }
    let mut cued = Vec::new();
    let mut by_id: Vec<(String, ImportTrack)> = Vec::new();
    let mut by_location: HashMap<String, ImportTrack> = HashMap::new();
    for raw in tags(text, "TRACK") {
        let attrs = attributes(raw);
        let (id, location) = (attribute(&attrs, "TrackID"), attribute(&attrs, "Location"));
        if id.is_none() && location.is_none() {
            continue;
        }
        let track = ImportTrack {
            path: location.map(|location| path_value(location, base)),
            title: attribute(&attrs, "Name").map(String::from),
            artist: attribute(&attrs, "Artist").map(String::from),
            album: attribute(&attrs, "Album").map(String::from),
            duration: attribute(&attrs, "TotalTime").and_then(leading_number),
            bpm: attribute(&attrs, "AverageBpm").and_then(leading_number),
            cues: id
                .or(location)
                .and_then(|key| cues_of.get(key))
                .cloned()
                .unwrap_or_default(),
        }
        .compact();
        if !track.cues.is_empty() && !cued.contains(&track) {
            cued.push(track.clone());
        }
        if let Some(id) = id {
            by_id.retain(|(key, _)| key != id);
            by_id.push((id.to_string(), track.clone()));
        }
        if let Some(location) = location {
            by_location.insert(location.to_string(), track.clone());
        }
        if let Some(path) = &track.path {
            by_location.insert(path.clone(), track.clone());
        }
    }
    let lookup_id = |key: &str| {
        by_id
            .iter()
            .find(|(id, _)| id == key)
            .map(|(_, t)| t.clone())
    };
    let mut playlists = Vec::new();
    let is_playlist = |attrs: &str| {
        let attrs = attributes(attrs);
        attrs
            .iter()
            .any(|(key, value)| key == "Type" && value == "1")
    };
    for (raw, body) in blocks(text, "NODE", is_playlist) {
        let attrs = attributes(raw);
        let key_type = attribute(&attrs, "KeyType").unwrap_or("0");
        let tracks = tags(body, "TRACK")
            .into_iter()
            .filter_map(|raw| {
                let key = attribute(&attributes(raw), "Key")?.to_string();
                if key_type == "1" {
                    return Some(by_location.get(&key).cloned().unwrap_or(ImportTrack {
                        path: Some(path_value(&key, None)),
                        ..ImportTrack::default()
                    }));
                }
                lookup_id(&key).or_else(|| by_location.get(&key).cloned())
            })
            .collect();
        playlists.push(ImportPlaylist {
            name: attribute(&attrs, "Name")
                .map(String::from)
                .unwrap_or_else(|| stem(file)),
            tracks,
        });
    }
    if playlists.is_empty() && !by_id.is_empty() {
        playlists.push(ImportPlaylist {
            name: stem(file),
            tracks: by_id.into_iter().map(|(_, track)| track).collect(),
        });
    }
    ParsedImport {
        format: PlaylistFormat::Rekordbox,
        playlists,
        cued,
    }
}

fn traktor_part(value: &str) -> String {
    let separator = MAIN_SEPARATOR_STR.to_string();
    let trimmed = value.trim();
    match trimmed.strip_prefix("/:") {
        Some(rest) => format!("{separator}{}", rest.replace(':', &separator)),
        None => trimmed.replace(':', &separator),
    }
}

fn traktor_path(attrs: &[(String, String)]) -> Option<String> {
    let file = attribute(attrs, "FILE")?;
    let directory = traktor_part(attribute(attrs, "DIR").unwrap_or(""));
    let volume = traktor_part(attribute(attrs, "VOLUME").unwrap_or(""));
    let combined = if directory.is_empty() {
        file.to_string()
    } else if directory.ends_with(MAIN_SEPARATOR) {
        format!("{directory}{file}")
    } else {
        format!("{directory}{MAIN_SEPARATOR}{file}")
    };
    if Path::new(&combined).is_absolute() || volume.is_empty() {
        return Some(combined);
    }
    Some(normalize(&Path::new(&volume).join(combined)))
}

fn first_tag_attrs(body: &str, name: &str) -> Vec<(String, String)> {
    tags(body, name)
        .first()
        .map(|raw| attributes(raw))
        .unwrap_or_default()
}

pub(super) fn traktor(file: &Path, text: &str) -> ParsedImport {
    let mut by_key: HashMap<String, ImportTrack> = HashMap::new();
    let mut collection = Vec::new();
    for (raw, body) in blocks(text, "ENTRY", |_| true) {
        let Some(location_raw) = tags(body, "LOCATION").into_iter().next() else {
            continue;
        };
        let entry = attributes(raw);
        let location = attributes(location_raw);
        let info = first_tag_attrs(body, "INFO");
        let path = traktor_path(&location);
        let track = ImportTrack {
            path: path.clone(),
            title: attribute(&entry, "TITLE").map(String::from),
            artist: attribute(&entry, "ARTIST").map(String::from),
            album: attribute(&first_tag_attrs(body, "ALBUM"), "TITLE").map(String::from),
            duration: attribute(&info, "PLAYTIME_FLOAT")
                .or_else(|| attribute(&info, "PLAYTIME"))
                .and_then(leading_number),
            bpm: attribute(&first_tag_attrs(body, "TEMPO"), "BPM").and_then(leading_number),
            cues: Vec::new(),
        }
        .compact();
        collection.push(track.clone());
        let part = |name| attribute(&location, name).unwrap_or("").to_string();
        let keys = [
            path,
            attribute(&location, "FILE").map(String::from),
            Some(format!("{}{}", part("DIR"), part("FILE"))),
            Some(format!("{}{}{}", part("VOLUME"), part("DIR"), part("FILE"))),
        ];
        for key in keys.into_iter().flatten().filter(|key| !key.is_empty()) {
            by_key.insert(key, track.clone());
        }
    }
    let is_playlist = |attrs: &str| {
        attributes(attrs)
            .iter()
            .any(|(key, value)| key == "TYPE" && value == "PLAYLIST")
    };
    let mut playlists = Vec::new();
    for (raw, body) in blocks(text, "NODE", is_playlist) {
        let attrs = attributes(raw);
        let tracks = tags(body, "PRIMARYKEY")
            .into_iter()
            .filter_map(|raw| {
                let key = attribute(&attributes(raw), "KEY")?.to_string();
                Some(by_key.get(&key).cloned().unwrap_or(ImportTrack {
                    path: Some(path_value(&key, None)),
                    ..ImportTrack::default()
                }))
            })
            .collect();
        playlists.push(ImportPlaylist {
            name: attribute(&attrs, "NAME")
                .map(String::from)
                .unwrap_or_else(|| stem(file)),
            tracks,
        });
    }
    if playlists.is_empty() && !collection.is_empty() {
        playlists.push(ImportPlaylist {
            name: stem(file),
            tracks: collection,
        });
    }
    ParsedImport {
        format: PlaylistFormat::Traktor,
        playlists,
        cued: Vec::new(),
    }
}

/// Serato's `ptrk` records hold each track's path as UTF-16BE inside nested `o...` records.
fn serato_paths(bytes: &[u8], out: &mut Vec<String>) {
    let mut offset = 0;
    while offset + 8 <= bytes.len() {
        let tag = &bytes[offset..offset + 4];
        let length = u32::from_be_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]) as usize;
        offset += 8;
        let Some(data) = bytes.get(offset..offset + length) else {
            break;
        };
        if tag == b"otrk" {
            let mut inner = 0;
            while inner + 8 <= data.len() {
                let length = u32::from_be_bytes([
                    data[inner + 4],
                    data[inner + 5],
                    data[inner + 6],
                    data[inner + 7],
                ]) as usize;
                let Some(value) = data.get(inner + 8..inner + 8 + length) else {
                    break;
                };
                if &data[inner..inner + 4] == b"ptrk" {
                    out.push(utf16_be(value));
                    break;
                }
                inner += 8 + length;
            }
        } else if tag.first() == Some(&b'o') {
            serato_paths(data, out);
        }
        offset += length;
    }
}

fn utf16_be(data: &[u8]) -> String {
    let units: Vec<u16> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_be_bytes(*pair))
        .filter(|unit| *unit != 0 && *unit != 0xfeff)
        .collect();
    String::from_utf16_lossy(&units).trim().to_string()
}

pub(super) fn serato(file: &Path, bytes: &[u8]) -> ParsedImport {
    let path = file.to_string_lossy();
    let marker = format!("{MAIN_SEPARATOR}_Serato_{MAIN_SEPARATOR}Subcrates{MAIN_SEPARATOR}");
    let root = match path.find(&marker) {
        Some(index) => PathBuf::from(&path[..index]),
        None => file.parent().map(Path::to_path_buf).unwrap_or_default(),
    };
    let mut paths = Vec::new();
    serato_paths(bytes, &mut paths);
    let tracks = paths
        .into_iter()
        .filter(|path| !path.is_empty())
        .map(|path| {
            ImportTrack {
                path: Some(path_value(&path, Some(&root))),
                ..ImportTrack::default()
            }
            .compact()
        })
        .collect();
    ParsedImport {
        format: PlaylistFormat::SeratoCrate,
        playlists: vec![ImportPlaylist {
            name: stem(file),
            tracks,
        }],
        cued: Vec::new(),
    }
}
