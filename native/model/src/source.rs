//! The selected source: which tracks the list shows, ported from `source.ts` and
//! `use-paged-library.ts`.

use playhead_core::library::TrackQuery;

use crate::records::{LibraryTrack, SelectedSource, SourceType};
use crate::settings::{LibraryMode, SortDirection, TrackListSort};
use crate::shell::LibraryShell;

/// Fixes a selection that does not fit the library mode (folders in library mode and the
/// reverse). Returns whether it changed.
pub fn normalize_for_mode(shell: &mut LibraryShell) -> bool {
    let kind = shell.selected_source.as_ref().map(|source| source.kind);
    let next = match shell.settings.library.mode {
        LibraryMode::Library if matches!(kind, None | Some(SourceType::Folder)) => {
            Some(SelectedSource::new(SourceType::LibraryTracks, None))
        }
        LibraryMode::Folder
            if matches!(
                kind,
                Some(
                    SourceType::LibraryArtists
                        | SourceType::LibraryArtist
                        | SourceType::LibraryAlbums
                        | SourceType::LibraryAlbum
                        | SourceType::LibraryTracks
                )
            ) =>
        {
            shell
                .folders
                .first()
                .map(|folder| SelectedSource::new(SourceType::Folder, Some(folder.id.clone())))
        }
        _ => {
            if !shell.settings.library.show_subfolders {
                if let Some(source) = shell.selected_source.as_mut() {
                    if source.kind == SourceType::Folder && source.path.is_some() {
                        source.path = None;
                        return true;
                    }
                }
            }
            return false;
        }
    };
    shell.selected_source = next;
    true
}

/// The paged query for a source, or `None` for sources that are not track lists (artist and
/// album grids, SoundCloud).
pub fn track_query(source: &SelectedSource, sort: Option<&TrackListSort>) -> Option<TrackQuery> {
    if matches!(
        source.kind,
        SourceType::Soundcloud | SourceType::LibraryArtists | SourceType::LibraryAlbums
    ) {
        return None;
    }
    let mut query = TrackQuery {
        source_type: source.kind.as_str().to_string(),
        source_id: source.id.clone(),
        ..Default::default()
    };
    if let Some(sort) = sort {
        query.sort_column = Some(sort.column.clone());
        query.sort_direction = Some(match sort.direction {
            SortDirection::Asc => "asc".into(),
            SortDirection::Desc => "desc".into(),
        });
    }
    if source.kind == SourceType::Folder {
        if let Some(path) = &source.path {
            query.subfolder_path = Some(path.clone());
            query.include_subfolders = Some(true);
        }
    }
    Some(query)
}

/// A readable name for a source, for queue headers and window titles.
pub fn title(shell: &LibraryShell, source: &SelectedSource) -> String {
    let id = source.id.as_deref().unwrap_or("");
    match source.kind {
        SourceType::Folder => match &source.path {
            Some(path) => std::path::Path::new(path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            None => shell.folder(id).map(|f| f.name.clone()).unwrap_or_default(),
        },
        SourceType::Playlist => shell
            .playlist(id)
            .map(|p| p.name.clone())
            .unwrap_or_default(),
        SourceType::Tag => shell.tag(id).map(|t| t.name.clone()).unwrap_or_default(),
        SourceType::SmartPlaylist => shell
            .smart_playlist(id)
            .map(|p| p.name.clone())
            .unwrap_or_default(),
        SourceType::Loved => "Loved".into(),
        SourceType::RecentlyPlayed => "Recently Played".into(),
        SourceType::LibraryArtists => "Artists".into(),
        SourceType::LibraryAlbums => "Albums".into(),
        SourceType::LibraryTracks => "Tracks".into(),
        SourceType::LibraryArtist | SourceType::LibraryAlbum => {
            id.split("::").last().unwrap_or(id).to_string()
        }
        SourceType::Soundcloud => "SoundCloud".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::LibraryFolder;

    #[test]
    fn folder_mode_leaves_library_sources() {
        let mut shell = LibraryShell::default();
        shell.settings.library.mode = LibraryMode::Folder;
        shell.folders.push(LibraryFolder {
            id: "f".into(),
            ..Default::default()
        });
        shell.selected_source = Some(SelectedSource::new(SourceType::LibraryTracks, None));
        assert!(normalize_for_mode(&mut shell));
        assert!(shell.selected_source.unwrap().is(SourceType::Folder, "f"));
    }

    #[test]
    fn subfolder_query_always_includes_nested_tracks() {
        let mut source = SelectedSource::new(SourceType::Folder, Some("f".into()));
        source.path = Some("/m/year".into());
        let query = track_query(&source, None).unwrap();
        assert_eq!(query.subfolder_path.as_deref(), Some("/m/year"));
        assert_eq!(query.include_subfolders, Some(true));
        assert!(track_query(
            &SelectedSource::new(SourceType::LibraryAlbums, None),
            None,
        )
        .is_none());
    }

    #[test]
    fn hiding_subfolders_clears_selected_subfolder_path() {
        let mut shell = LibraryShell::default();
        shell.settings.library.mode = LibraryMode::Folder;
        shell.settings.library.show_subfolders = false;
        let mut source = SelectedSource::new(SourceType::Folder, Some("f".into()));
        source.path = Some("/m/year".into());
        shell.selected_source = Some(source);
        assert!(normalize_for_mode(&mut shell));
        assert_eq!(shell.selected_source.unwrap().path, None);
    }
}

/// `getLibraryKey`: trimmed, lowercased, or `unknown`.
pub fn library_key(value: &str) -> String {
    let key = value.trim().to_lowercase();
    if key.is_empty() {
        "unknown".to_string()
    } else {
        key
    }
}

/// The `library-artist` source id for a track (`getTrackArtistId`).
pub fn artist_id(track: &LibraryTrack) -> String {
    let artist = [
        track.album_artist.as_deref().unwrap_or(""),
        track.artist.as_str(),
    ]
    .into_iter()
    .find(|name| !name.is_empty())
    .unwrap_or("Unknown Artist");
    library_key(artist)
}

/// The `library-album` source id for a track (`getTrackAlbumId`).
pub fn album_id(track: &LibraryTrack) -> String {
    let album = track
        .album
        .as_deref()
        .filter(|name| !name.is_empty())
        .unwrap_or("Unknown Album");
    format!("{}::{}", artist_id(track), library_key(album))
}

#[cfg(test)]
mod key_tests {
    use super::*;

    #[test]
    fn artist_and_album_ids_match_electron() {
        let track = LibraryTrack {
            artist: " Drone ".into(),
            album: Some("Turbo EP".into()),
            ..Default::default()
        };
        assert_eq!(artist_id(&track), "drone");
        assert_eq!(album_id(&track), "drone::turbo ep");
        assert_eq!(
            album_id(&LibraryTrack::default()),
            "unknown artist::unknown album"
        );
    }
}
