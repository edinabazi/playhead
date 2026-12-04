use super::collections::fallback_source;
use super::{now_iso, Change};
use crate::records::{MatchMode, SelectedSource, SmartPlaylist, SmartPlaylistRule, SourceType};
use crate::shell::{LibraryShell, ShellKey};

#[derive(Clone, Debug, PartialEq)]
pub struct SmartPlaylistDraft {
    pub name: String,
    pub match_mode: MatchMode,
    pub rules: Vec<SmartPlaylistRule>,
}

/// Creates (when `existing_id` is `None`) or updates a smart playlist, then selects it.
pub fn save_smart_playlist(
    shell: &mut LibraryShell,
    existing_id: Option<&str>,
    draft: SmartPlaylistDraft,
) -> Change {
    let now = now_iso();
    let id = match existing_id.and_then(|id| shell.smart_playlists.iter_mut().find(|p| p.id == id))
    {
        Some(playlist) => {
            playlist.name = draft.name;
            playlist.match_mode = draft.match_mode;
            playlist.rules = draft.rules;
            playlist.updated_at = now;
            playlist.id.clone()
        }
        None => {
            let playlist = SmartPlaylist {
                id: uuid::Uuid::new_v4().to_string(),
                name: draft.name,
                match_mode: draft.match_mode,
                rules: draft.rules,
                created_at: now.clone(),
                updated_at: now,
                extra: Default::default(),
            };
            let id = playlist.id.clone();
            shell.smart_playlists.push(playlist);
            id
        }
    };
    shell.selected_source = Some(SelectedSource::new(SourceType::SmartPlaylist, Some(id)));
    Change::keys(&[ShellKey::SmartPlaylists, ShellKey::SelectedSource])
}

pub fn delete_smart_playlist(shell: &mut LibraryShell, id: &str) -> Change {
    shell.smart_playlists.retain(|playlist| playlist.id != id);
    let mut keys = vec![ShellKey::SmartPlaylists];
    if shell
        .selected_source
        .as_ref()
        .is_some_and(|source| source.is(SourceType::SmartPlaylist, id))
    {
        shell.selected_source = fallback_source(shell, false);
        keys.push(ShellKey::SelectedSource);
    }
    Change::keys(&keys)
}
