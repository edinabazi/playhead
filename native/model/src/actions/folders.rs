//! Removing a folder from Playhead (`removeFolderFromPlayhead` in `App.tsx`).

use super::{remove_tracks, Change};
use crate::records::{SelectedSource, SourceType};
use crate::settings::LibraryMode;
use crate::shell::{LibraryShell, ShellKey};

/// Drops the folder and forgets its tracks everywhere. Returns the change to save and the ids
/// of the tracks that went with it, which the caller deletes from the track table. The music
/// files themselves are never touched.
pub fn remove_folder(shell: &mut LibraryShell, folder_id: &str) -> (Change, Vec<String>) {
    let Some(index) = shell
        .folders
        .iter()
        .position(|folder| folder.id == folder_id)
    else {
        return (Change::none(), Vec::new());
    };
    let folder = shell.folders.remove(index);
    let removed = folder.track_ids;
    let mut change = remove_tracks(shell, &removed);
    let selected = shell
        .selected_source
        .as_ref()
        .is_some_and(|source| source.is(SourceType::Folder, folder_id));
    if selected {
        shell.selected_source = if shell.settings.library.mode == LibraryMode::Library {
            Some(SelectedSource::new(SourceType::LibraryTracks, None))
        } else if let Some(next) = shell.folders.first() {
            Some(SelectedSource::new(
                SourceType::Folder,
                Some(next.id.clone()),
            ))
        } else {
            shell.playlists.first().map(|playlist| {
                SelectedSource::new(SourceType::Playlist, Some(playlist.id.clone()))
            })
        };
        change.keys.push(ShellKey::SelectedSource);
    }
    (change, removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::{LibraryFolder, LibraryPlaylist};

    fn folder(id: &str, tracks: &[&str]) -> LibraryFolder {
        LibraryFolder {
            id: id.into(),
            name: id.into(),
            path: format!("/music/{id}"),
            track_ids: tracks.iter().map(|id| id.to_string()).collect(),
            metadata_version: None,
            extra: Default::default(),
        }
    }

    #[test]
    fn removes_folder_and_its_tracks_from_lists() {
        let mut shell = LibraryShell {
            folders: vec![folder("a", &["1", "2"]), folder("b", &["3"])],
            ..LibraryShell::default()
        };
        shell.playlists = vec![LibraryPlaylist {
            id: "p".into(),
            track_ids: vec!["1".into(), "3".into()],
            ..Default::default()
        }];
        shell.favorite_track_ids = vec!["2".into(), "3".into()];
        let (change, removed) = remove_folder(&mut shell, "a");
        assert_eq!(removed, vec!["1".to_string(), "2".to_string()]);
        assert_eq!(shell.folders.len(), 1);
        assert_eq!(shell.playlists[0].track_ids, vec!["3".to_string()]);
        assert_eq!(shell.favorite_track_ids, vec!["3".to_string()]);
        assert!(change.keys.contains(&ShellKey::Folders));
    }

    #[test]
    fn moves_selection_off_the_removed_folder() {
        let mut shell = LibraryShell::default();
        shell.settings.library.mode = LibraryMode::Folder;
        shell.folders = vec![folder("a", &[]), folder("b", &[])];
        shell.selected_source = Some(SelectedSource::new(SourceType::Folder, Some("a".into())));
        remove_folder(&mut shell, "a");
        assert!(shell
            .selected_source
            .as_ref()
            .is_some_and(|source| source.is(SourceType::Folder, "b")));
        shell.settings.library.mode = LibraryMode::Library;
        shell.selected_source = Some(SelectedSource::new(SourceType::Folder, Some("b".into())));
        remove_folder(&mut shell, "b");
        assert_eq!(
            shell.selected_source.map(|source| source.kind),
            Some(SourceType::LibraryTracks)
        );
    }

    #[test]
    fn unknown_folder_changes_nothing() {
        let mut shell = LibraryShell::default();
        let (change, removed) = remove_folder(&mut shell, "missing");
        assert!(change.keys.is_empty() && removed.is_empty());
    }
}
