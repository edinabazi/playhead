use std::collections::HashSet;

use super::collections::fallback_source;
use super::{Change, Toast};
use crate::records::SourceType;
use crate::shell::{LibraryShell, ShellKey};

/// Hearts or un-hearts a track.
pub fn toggle_favorite(shell: &mut LibraryShell, track_id: &str) -> Change {
    let was_favorite = shell.is_favorite(track_id);
    if was_favorite {
        shell.favorite_track_ids.retain(|id| id != track_id);
    } else {
        shell.favorite_track_ids.push(track_id.to_string());
    }
    let mut keys = vec![ShellKey::FavoriteTrackIds];
    let on_loved = shell
        .selected_source
        .as_ref()
        .is_some_and(|source| source.kind == SourceType::Loved);
    if shell.favorite_track_ids.is_empty() && on_loved {
        shell.selected_source = fallback_source(shell, false);
        keys.push(ShellKey::SelectedSource);
    }
    let action = if was_favorite {
        "Removed from Loved"
    } else {
        "Added to Loved"
    };
    Change {
        keys,
        toast: Some(Toast::Track {
            action: action.into(),
            track_id: track_id.into(),
            detail: None,
        }),
    }
}

/// Forgets removed tracks everywhere they are referenced.
pub fn remove_tracks(shell: &mut LibraryShell, track_ids: &[String]) -> Change {
    let removed: HashSet<&String> = track_ids.iter().collect();
    for list in [&mut shell.playlists, &mut shell.tags] {
        for item in list.iter_mut() {
            item.track_ids.retain(|id| !removed.contains(id));
        }
    }
    shell.favorite_track_ids.retain(|id| !removed.contains(id));
    for folder in &mut shell.folders {
        folder.track_ids.retain(|id| !removed.contains(id));
    }
    Change::keys(&[
        ShellKey::Playlists,
        ShellKey::Tags,
        ShellKey::FavoriteTrackIds,
        ShellKey::Folders,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::SelectedSource;

    #[test]
    fn unloving_last_track_leaves_loved() {
        let mut shell = LibraryShell::default();
        toggle_favorite(&mut shell, "a");
        assert!(shell.is_favorite("a"));
        shell.selected_source = Some(SelectedSource::new(SourceType::Loved, None));
        let change = toggle_favorite(&mut shell, "a");
        assert!(!shell.is_favorite("a"));
        assert!(shell.selected_source.is_none());
        assert!(change.keys.contains(&ShellKey::SelectedSource));
    }
}
