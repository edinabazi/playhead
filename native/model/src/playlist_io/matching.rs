//! Matching imported tracks to the library and creating the playlists (`importPlaylist`,
//! `createTrackMatchIndexes` and `findImportedTrackId` in `App.tsx`).

use std::collections::{HashMap, HashSet};

use super::{ImportTrack, ParsedImport};
use crate::actions::{
    create_collection, import_hot_cues, Change, CollectionKind, IncomingCue, Toast, Tone,
};
use crate::records::LibraryTrack;
use crate::shell::LibraryShell;
use crate::shell::ShellKey;

fn text(value: Option<&str>) -> String {
    value.unwrap_or("").trim().to_lowercase()
}

fn path_key(value: Option<&str>) -> String {
    text(value).replace('\\', "/")
}

fn last_part(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn rounded(duration: Option<f64>) -> String {
    match duration {
        Some(value) if value.is_finite() && value > 0.0 => format!("{}", value.round()),
        _ => String::new(),
    }
}

fn title_artist_key(artist: Option<&str>, title: Option<&str>) -> String {
    let (artist, title) = (text(artist), text(title));
    if artist.is_empty() || title.is_empty() {
        String::new()
    } else {
        format!("{artist}|{title}")
    }
}

fn metadata_key(artist: Option<&str>, title: Option<&str>, duration: Option<f64>) -> String {
    let key = title_artist_key(artist, title);
    let duration = rounded(duration);
    if key.is_empty() || duration.is_empty() {
        String::new()
    } else {
        format!("{key}|{duration}")
    }
}

/// A key that two tracks share matches neither, so ambiguous names never pick the wrong one.
fn set_unique(map: &mut HashMap<String, Option<String>>, key: String, id: &str) {
    if key.is_empty() {
        return;
    }
    let entry = map.entry(key).or_insert_with(|| Some(id.to_string()));
    if entry.as_deref() != Some(id) {
        *entry = None;
    }
}

struct Indexes {
    by_path: HashMap<String, String>,
    by_file_name: HashMap<String, Option<String>>,
    by_metadata: HashMap<String, Option<String>>,
    by_title_artist: HashMap<String, Option<String>>,
}

impl Indexes {
    fn new<'a>(tracks: impl IntoIterator<Item = &'a LibraryTrack>) -> Self {
        let mut indexes = Self {
            by_path: HashMap::new(),
            by_file_name: HashMap::new(),
            by_metadata: HashMap::new(),
            by_title_artist: HashMap::new(),
        };
        for track in tracks {
            let path = path_key(Some(&track.path));
            if !path.is_empty() {
                indexes.by_path.insert(path, track.id.clone());
            }
            set_unique(
                &mut indexes.by_file_name,
                text(Some(&track.file_name)),
                &track.id,
            );
            set_unique(
                &mut indexes.by_file_name,
                text(Some(last_part(&track.path))),
                &track.id,
            );
            let (artist, title) = (Some(track.artist.as_str()), Some(track.title.as_str()));
            set_unique(
                &mut indexes.by_metadata,
                metadata_key(artist, title, Some(track.duration)),
                &track.id,
            );
            set_unique(
                &mut indexes.by_title_artist,
                title_artist_key(artist, title),
                &track.id,
            );
        }
        indexes
    }

    fn find(&self, track: &ImportTrack) -> Option<String> {
        let unique =
            |map: &HashMap<String, Option<String>>, key: String| map.get(&key).cloned().flatten();
        let path = path_key(track.path.as_deref());
        if !path.is_empty() {
            if let Some(id) = self.by_path.get(&path) {
                return Some(id.clone());
            }
            let file = text(track.path.as_deref().map(last_part));
            if let Some(id) = unique(&self.by_file_name, file) {
                return Some(id);
            }
        }
        let (artist, title) = (track.artist.as_deref(), track.title.as_deref());
        unique(
            &self.by_metadata,
            metadata_key(artist, title, track.duration),
        )
        .or_else(|| unique(&self.by_title_artist, title_artist_key(artist, title)))
    }
}

#[derive(Debug, PartialEq)]
pub struct ImportOutcome {
    pub playlists: usize,
    pub tracks: usize,
    pub unmatched: usize,
    /// Hot cues added to library tracks, and how many tracks got them.
    pub cues: usize,
    pub cued_tracks: usize,
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// Creates a playlist for each imported one that matched at least one library track, selects
/// the last, and says what happened in Electron's words.
pub fn import_playlists(
    shell: &mut LibraryShell,
    parsed: &ParsedImport,
    library: &[LibraryTrack],
) -> (Change, ImportOutcome) {
    let indexes = Indexes::new(library);
    let mut outcome = ImportOutcome {
        playlists: 0,
        tracks: 0,
        unmatched: 0,
        cues: 0,
        cued_tracks: 0,
    };
    let mut change = Change::none();
    for playlist in &parsed.playlists {
        let mut seen = HashSet::new();
        let mut ids = Vec::new();
        for track in &playlist.tracks {
            match indexes.find(track) {
                Some(id) => {
                    if seen.insert(id.clone()) {
                        ids.push(id);
                    }
                }
                None => outcome.unmatched += 1,
            }
        }
        if ids.is_empty() {
            continue;
        }
        let created = create_collection(shell, CollectionKind::Playlist, &playlist.name, &ids, true);
        for key in created.keys {
            if !change.keys.contains(&key) {
                change.keys.push(key);
            }
        }
        outcome.playlists += 1;
        outcome.tracks += ids.len();
    }
    for track in &parsed.cued {
        let Some(id) = indexes.find(track) else {
            continue;
        };
        let incoming: Vec<IncomingCue> = track
            .cues
            .iter()
            .map(|cue| IncomingCue {
                slot: cue.slot,
                time: cue.time,
                label: cue.label.as_deref(),
                color: cue.color,
            })
            .collect();
        let added = import_hot_cues(shell, &id, &incoming);
        if added > 0 {
            outcome.cues += added;
            outcome.cued_tracks += 1;
        }
    }
    if outcome.cues > 0 && !change.keys.contains(&ShellKey::TrackMarkers) {
        change.keys.push(ShellKey::TrackMarkers);
    }
    let cue_note = (outcome.cues > 0).then(|| {
        format!(
            "Added {} to {}.",
            plural(outcome.cues, "hot cue", "hot cues"),
            plural(outcome.cued_tracks, "track", "tracks")
        )
    });
    let toast = if outcome.playlists == 0 && cue_note.is_some() {
        Toast::message(cue_note.clone().unwrap_or_default())
    } else if outcome.playlists == 0 {
        let text = if parsed.format == crate::playlist_format::PlaylistFormat::DjayPro {
            if parsed.cued.is_empty() {
                "No saved cue points found in that djay Pro library."
            } else {
                "No new djay Pro cue points matched your Playhead library."
            }
        } else if outcome.unmatched > 0 {
            "No imported tracks matched your Playhead library."
        } else {
            "No playlists found in that file."
        };
        Toast::Message {
            text: text.into(),
            tone: Tone::Error,
        }
    } else {
        let skipped = if outcome.unmatched > 0 {
            format!(" {} unmatched.", outcome.unmatched)
        } else {
            String::new()
        };
        let cues = cue_note.map(|note| format!(" {note}")).unwrap_or_default();
        Toast::message(format!(
            "Imported {} with {}.{skipped}{cues}",
            plural(outcome.playlists, "playlist", "playlists"),
            plural(outcome.tracks, "track", "tracks"),
        ))
    };
    (change.with_toast(toast), outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playlist_format::PlaylistFormat;
    use crate::playlist_io::ImportPlaylist;

    fn track(id: &str, path: &str, title: &str, artist: &str, duration: f64) -> LibraryTrack {
        LibraryTrack {
            id: id.into(),
            path: path.into(),
            file_name: last_part(path).into(),
            title: title.into(),
            artist: artist.into(),
            duration,
            ..LibraryTrack::default()
        }
    }

    #[test]
    fn matches_by_path_file_name_then_metadata() {
        let library = vec![
            track("a", "/m/Coco.flac", "Coco", "Alix Perez", 241.6),
            track("b", "/m/x/Intro.mp3", "Intro", "One", 60.0),
            track("c", "/m/y/Intro.mp3", "Intro", "Two", 61.0),
        ];
        let wanted = |path: Option<&str>, title: Option<&str>, artist: Option<&str>| ImportTrack {
            path: path.map(String::from),
            title: title.map(String::from),
            artist: artist.map(String::from),
            duration: Some(242.0),
            ..ImportTrack::default()
        };
        let parsed = ParsedImport {
            format: PlaylistFormat::M3u,
            playlists: vec![ImportPlaylist {
                name: "Set".into(),
                tracks: vec![
                    wanted(Some("/M/COCO.flac"), None, None),
                    wanted(Some("/elsewhere/Coco.flac"), None, None),
                    wanted(Some("/elsewhere/Intro.mp3"), None, None),
                    wanted(None, Some("coco"), Some("alix perez")),
                ],
            }],
            cued: Vec::new(),
        };
        let mut shell = LibraryShell::default();
        let (change, outcome) = import_playlists(&mut shell, &parsed, &library);
        assert_eq!(
            outcome,
            ImportOutcome {
                playlists: 1,
                tracks: 1,
                unmatched: 1,
                cues: 0,
                cued_tracks: 0,
            }
        );
        assert_eq!(shell.playlists[0].name, "Set");
        assert_eq!(shell.playlists[0].track_ids, vec!["a".to_string()]);
        assert_eq!(
            change.toast,
            Some(Toast::message(
                "Imported 1 playlist with 1 track. 1 unmatched."
            ))
        );
    }
}
