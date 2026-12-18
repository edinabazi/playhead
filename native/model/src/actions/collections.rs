//! Playlists and tags: both are named, ordered lists of track ids.

use std::collections::HashSet;

use super::{now_iso, Change, Toast};
use crate::list::{move_before_or_after, DropEdge};
use crate::records::{LibraryPlaylist, SelectedSource, SourceType};
use crate::settings::LibraryMode;
use crate::shell::{LibraryShell, ShellKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionKind {
    Playlist,
    Tag,
}

impl CollectionKind {
    fn key(self) -> ShellKey {
        match self {
            Self::Playlist => ShellKey::Playlists,
            Self::Tag => ShellKey::Tags,
        }
    }

    fn source(self) -> SourceType {
        match self {
            Self::Playlist => SourceType::Playlist,
            Self::Tag => SourceType::Tag,
        }
    }

    fn list(self, shell: &mut LibraryShell) -> &mut Vec<LibraryPlaylist> {
        match self {
            Self::Playlist => &mut shell.playlists,
            Self::Tag => &mut shell.tags,
        }
    }

    fn default_name(self) -> &'static str {
        match self {
            Self::Playlist => "New Playlist",
            Self::Tag => "New Tag",
        }
    }
}

fn unique_ids(track_ids: &[String], blocked: &[String]) -> Vec<String> {
    let mut seen: HashSet<&String> = blocked.iter().collect();
    track_ids
        .iter()
        .filter(|id| seen.insert(id))
        .cloned()
        .collect()
}

fn name_taken(list: &[LibraryPlaylist], name: &str, except: Option<&str>) -> bool {
    let wanted = name.trim().to_lowercase();
    list.iter()
        .any(|item| Some(item.id.as_str()) != except && item.name.trim().to_lowercase() == wanted)
}

/// Creates a playlist or tag holding `track_ids`, optionally selecting it.
pub fn create_collection(
    shell: &mut LibraryShell,
    kind: CollectionKind,
    name: &str,
    track_ids: &[String],
    select: bool,
) -> Change {
    let trimmed = name.trim();
    if kind == CollectionKind::Tag {
        if trimmed.is_empty() {
            return Change::none();
        }
        if name_taken(&shell.tags, trimmed, None) {
            return Change::none()
                .with_toast(Toast::message(format!("Tag already exists: {trimmed}")));
        }
    }
    let list = kind.list(shell);
    let number = list.len() + 1;
    let fallback = if number == 1 {
        kind.default_name().to_string()
    } else {
        format!("{} {number}", kind.default_name())
    };
    let prefix = if kind == CollectionKind::Playlist {
        "playlist"
    } else {
        "tag"
    };
    let now = now_iso();
    let ids = unique_ids(track_ids, &[]);
    let item = LibraryPlaylist {
        id: format!("{prefix}-{}", uuid::Uuid::new_v4()),
        name: if trimmed.is_empty() {
            fallback
        } else {
            trimmed.to_string()
        },
        track_ids: ids.clone(),
        created_at: now.clone(),
        updated_at: now,
        extra: Default::default(),
    };
    let toast = match (kind, ids.len()) {
        (CollectionKind::Playlist, 1) => Toast::Track {
            action: "Playlist created".into(),
            track_id: ids[0].clone(),
            detail: Some(format!("Added to {}", item.name)),
        },
        (CollectionKind::Playlist, 0) => Toast::message(format!("Playlist created: {}", item.name)),
        (CollectionKind::Playlist, n) => {
            Toast::message(format!("{n} tracks added to {}.", item.name))
        }
        (CollectionKind::Tag, 0) => Toast::message(format!("Tag created: {}", item.name)),
        (CollectionKind::Tag, n) => Toast::message(format!(
            "{n} {} tagged {}.",
            if n == 1 { "track" } else { "tracks" },
            item.name
        )),
    };
    let id = item.id.clone();
    kind.list(shell).push(item);
    if select {
        shell.selected_source = Some(SelectedSource::new(kind.source(), Some(id)));
        Change::keys(&[kind.key(), ShellKey::SelectedSource]).with_toast(toast)
    } else {
        Change::keys(&[kind.key()]).with_toast(toast)
    }
}

pub fn rename_collection(
    shell: &mut LibraryShell,
    kind: CollectionKind,
    id: &str,
    name: &str,
) -> Change {
    let trimmed = name.trim();
    let duplicate = kind == CollectionKind::Tag && name_taken(&shell.tags, trimmed, Some(id));
    let list = kind.list(shell);
    let Some(item) = list.iter_mut().find(|item| item.id == id) else {
        return Change::none();
    };
    if trimmed.is_empty() || trimmed == item.name {
        return Change::none();
    }
    if duplicate {
        return Change::none().with_toast(Toast::message(format!("Tag already exists: {trimmed}")));
    }
    item.name = trimmed.to_string();
    item.updated_at = now_iso();
    Change::keys(&[kind.key()])
}

pub fn delete_collection(shell: &mut LibraryShell, kind: CollectionKind, id: &str) -> Change {
    let list = kind.list(shell);
    let Some(index) = list.iter().position(|item| item.id == id) else {
        return Change::none();
    };
    let removed = list.remove(index);
    let mut keys = vec![kind.key()];
    if shell
        .selected_source
        .as_ref()
        .is_some_and(|source| source.is(kind.source(), id))
    {
        shell.selected_source = fallback_source(shell, kind == CollectionKind::Tag);
        keys.push(ShellKey::SelectedSource);
    }
    let noun = if kind == CollectionKind::Playlist {
        "Playlist"
    } else {
        "Tag"
    };
    Change {
        keys,
        toast: Some(Toast::message(format!("{noun} deleted: {}", removed.name))),
    }
}

/// Where selection goes when the selected source disappears.
pub(crate) fn fallback_source(shell: &LibraryShell, deep: bool) -> Option<SelectedSource> {
    if deep && shell.settings.library.mode == LibraryMode::Library {
        return Some(SelectedSource::new(SourceType::LibraryTracks, None));
    }
    if let Some(folder) = shell.folders.first() {
        return Some(SelectedSource::new(
            SourceType::Folder,
            Some(folder.id.clone()),
        ));
    }
    if !deep {
        return None;
    }
    if let Some(playlist) = shell.playlists.first() {
        return Some(SelectedSource::new(
            SourceType::Playlist,
            Some(playlist.id.clone()),
        ));
    }
    shell
        .tags
        .first()
        .map(|tag| SelectedSource::new(SourceType::Tag, Some(tag.id.clone())))
}

/// Appends tracks not already in the playlist or tag.
pub fn add_to_collection(
    shell: &mut LibraryShell,
    kind: CollectionKind,
    id: &str,
    track_ids: &[String],
) -> Change {
    let Some(item) = kind.list(shell).iter_mut().find(|item| item.id == id) else {
        return Change::none();
    };
    let added = unique_ids(track_ids, &item.track_ids);
    if added.is_empty() {
        return Change::none();
    }
    item.track_ids.extend(added.iter().cloned());
    item.updated_at = now_iso();
    let toast = match (kind, added.len()) {
        (CollectionKind::Playlist, 1) => Toast::Track {
            action: "Added to playlist".into(),
            track_id: added[0].clone(),
            detail: Some(item.name.clone()),
        },
        (CollectionKind::Tag, 1) => Toast::Track {
            action: "Tagged".into(),
            track_id: added[0].clone(),
            detail: Some(item.name.clone()),
        },
        (CollectionKind::Playlist, n) => {
            Toast::message(format!("{n} tracks added to {}.", item.name))
        }
        (CollectionKind::Tag, n) => Toast::message(format!("{n} tracks tagged {}.", item.name)),
    };
    Change::keys(&[kind.key()]).with_toast(toast)
}

pub fn remove_from_collection(
    shell: &mut LibraryShell,
    kind: CollectionKind,
    id: &str,
    track_ids: &[String],
) -> Change {
    let Some(item) = kind.list(shell).iter_mut().find(|item| item.id == id) else {
        return Change::none();
    };
    let remove: HashSet<&String> = track_ids.iter().collect();
    let mut removed = Vec::new();
    item.track_ids.retain(|track| {
        if remove.contains(track) {
            removed.push(track.clone());
            false
        } else {
            true
        }
    });
    if removed.is_empty() {
        return Change::none();
    }
    item.updated_at = now_iso();
    let toast = match (kind, removed.len()) {
        (CollectionKind::Playlist, 1) => Toast::Track {
            action: "Removed from playlist".into(),
            track_id: removed[0].clone(),
            detail: Some(item.name.clone()),
        },
        (CollectionKind::Tag, 1) => Toast::Track {
            action: "Removed tag".into(),
            track_id: removed[0].clone(),
            detail: Some(item.name.clone()),
        },
        (CollectionKind::Playlist, n) => {
            Toast::message(format!("{n} tracks removed from {}.", item.name))
        }
        (CollectionKind::Tag, n) => {
            Toast::message(format!("Removed tag {} from {n} tracks.", item.name))
        }
    };
    Change::keys(&[kind.key()]).with_toast(toast)
}

/// Moves tracks next to `target` inside a playlist (`reorderTrack`), keeping their order.
pub fn reorder_in_playlist(
    shell: &mut LibraryShell,
    id: &str,
    moving: &[String],
    target: &str,
    edge: DropEdge,
) -> Change {
    let Some(item) = shell.playlists.iter_mut().find(|item| item.id == id) else {
        return Change::none();
    };
    let next = move_before_or_after(&item.track_ids, moving, &target.to_string(), edge);
    if next == item.track_ids {
        return Change::none();
    }
    item.track_ids = next;
    item.updated_at = now_iso();
    Change::keys(&[ShellKey::Playlists])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_numbered_playlists_and_selects_them() {
        let mut shell = LibraryShell::default();
        create_collection(&mut shell, CollectionKind::Playlist, "", &[], true);
        let change = create_collection(
            &mut shell,
            CollectionKind::Playlist,
            " ",
            &["a".into(), "a".into()],
            true,
        );
        assert_eq!(shell.playlists[1].name, "New Playlist 2");
        assert_eq!(shell.playlists[1].track_ids, ["a"]);
        assert!(shell.playlists[1].id.starts_with("playlist-"));
        assert!(shell
            .selected_source
            .as_ref()
            .unwrap()
            .is(SourceType::Playlist, &shell.playlists[1].id));
        assert!(matches!(change.toast, Some(Toast::Track { .. })));
    }

    #[test]
    fn creating_without_select_preserves_current_source() {
        let mut shell = LibraryShell::default();
        let original = SelectedSource::new(SourceType::Folder, Some("f1".into()));
        shell.selected_source = Some(original.clone());
        let change = create_collection(
            &mut shell,
            CollectionKind::Playlist,
            "Night Drive",
            &["t1".into()],
            false,
        );
        assert_eq!(shell.playlists.len(), 1);
        assert_eq!(shell.playlists[0].name, "Night Drive");
        assert_eq!(shell.playlists[0].track_ids, ["t1"]);
        assert_eq!(shell.selected_source, Some(original));
        assert_eq!(change.keys, [ShellKey::Playlists]);
        assert!(matches!(change.toast, Some(Toast::Track { .. })));
    }

    #[test]
    fn rejects_duplicate_tag_names() {
        let mut shell = LibraryShell::default();
        create_collection(&mut shell, CollectionKind::Tag, "Warmup", &[], true);
        let change = create_collection(&mut shell, CollectionKind::Tag, "warmup", &[], true);
        assert!(change.is_empty());
        assert_eq!(shell.tags.len(), 1);
    }

    #[test]
    fn add_skips_existing_and_delete_moves_selection() {
        let mut shell = LibraryShell::default();
        create_collection(&mut shell, CollectionKind::Playlist, "P", &["a".into()], true);
        let id = shell.playlists[0].id.clone();
        let change = add_to_collection(
            &mut shell,
            CollectionKind::Playlist,
            &id,
            &["a".into(), "b".into(), "c".into()],
        );
        assert_eq!(shell.playlists[0].track_ids, ["a", "b", "c"]);
        assert_eq!(change.toast, Some(Toast::message("2 tracks added to P.")));
        delete_collection(&mut shell, CollectionKind::Playlist, &id);
        assert!(shell.playlists.is_empty());
        assert!(shell.selected_source.is_none());
    }

    #[test]
    fn reorders_inside_a_playlist() {
        let mut shell = LibraryShell::default();
        let ids: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        create_collection(&mut shell, CollectionKind::Playlist, "P", &ids, true);
        let id = shell.playlists[0].id.clone();
        let moving = ["a".to_string(), "c".to_string()];
        reorder_in_playlist(&mut shell, &id, &moving, "d", DropEdge::After);
        assert_eq!(shell.playlists[0].track_ids, ["b", "d", "a", "c"]);
        let change = reorder_in_playlist(&mut shell, &id, &moving, "a", DropEdge::Before);
        assert!(change.is_empty());
        reorder_in_playlist(&mut shell, &id, &["d".to_string()], "b", DropEdge::Before);
        assert_eq!(shell.playlists[0].track_ids, ["d", "b", "a", "c"]);
    }

    #[test]
    fn remove_from_collection_removes_tracks_and_toasts() {
        let mut shell = LibraryShell::default();
        create_collection(
            &mut shell,
            CollectionKind::Tag,
            "Warmup",
            &["a".into(), "b".into(), "c".into()],
            true,
        );
        let tag_id = shell.tags[0].id.clone();

        let single = remove_from_collection(&mut shell, CollectionKind::Tag, &tag_id, &["a".into()]);
        assert_eq!(shell.tags[0].track_ids, ["b", "c"]);
        assert_eq!(
            single.toast,
            Some(Toast::Track {
                action: "Removed tag".into(),
                track_id: "a".into(),
                detail: Some("Warmup".into()),
            })
        );

        let multi = remove_from_collection(
            &mut shell,
            CollectionKind::Tag,
            &tag_id,
            &["b".into(), "c".into()],
        );
        assert!(shell.tags[0].track_ids.is_empty());
        assert_eq!(
            multi.toast,
            Some(Toast::message("Removed tag Warmup from 2 tracks."))
        );
    }
}
