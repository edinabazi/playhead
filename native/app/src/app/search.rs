//! Opening the ⌘K search and acting on what was picked (`playSearchResult` in `App.tsx`).

use std::rc::Rc;

use gpui_kit::{App, AppContext, Context, Entity, Window};
use playhead_core::library::TrackQuery;
use playhead_model::records::{SelectedSource, SourceType};
use playhead_model::search;
use playhead_model::settings::LibraryMode;
use playhead_model::soundcloud::SEARCH_COLLECTION_ID;
use playhead_model::source;
use playhead_model::store::FolderTreeNode;

use super::PlayheadApp;
use crate::features::search::{SearchDialog, SearchPick};
use crate::features::settings::SettingsDialog;
use crate::features::tracks::TrackList;
use crate::stores::{IntegrationsStore, LibraryStore, PlaybackStore};

/// The open source's title when it has tracks to search.
fn scope_title(library: &LibraryStore) -> Option<String> {
    let shell = library.shell();
    let selected = shell.selected_source.as_ref()?;
    if !search::can_scope(selected.kind) {
        return None;
    }
    let query = source::track_query(selected, None, shell.settings.library.show_subfolders)?;
    let page = library
        .store()
        .query_tracks(&TrackQuery {
            limit: Some(1),
            ..query
        })
        .ok()?;
    (page.total > 0).then(|| source::title(shell, selected))
}

fn source_ids(library: &LibraryStore) -> Vec<String> {
    let shell = library.shell();
    shell
        .selected_source
        .as_ref()
        .and_then(|selected| {
            source::track_query(
                selected,
                shell.settings.session.track_list.sort.as_ref(),
                shell.settings.library.show_subfolders,
            )
        })
        .and_then(|query| library.store().query_track_ids(&query).ok())
        .unwrap_or_default()
}

fn pick(
    pick: SearchPick,
    library: &Entity<LibraryStore>,
    integrations: &Entity<IntegrationsStore>,
    playback: &Entity<PlaybackStore>,
    tracks: &Entity<TrackList>,
    cx: &mut App,
) {
    let (track, ids) = match pick {
        SearchPick::Artist(id) => {
            crate::telemetry::track(
                library,
                "search_picked",
                crate::telemetry::props([
                    ("mode", serde_json::Value::from("all")),
                    ("kind", serde_json::Value::from("artist")),
                ]),
                cx,
            );
            let source = SelectedSource::new(SourceType::LibraryArtist, Some(id));
            library.update(cx, |library, cx| library.select(source, cx));
            return;
        }
        SearchPick::Album(id) => {
            crate::telemetry::track(
                library,
                "search_picked",
                crate::telemetry::props([
                    ("mode", serde_json::Value::from("all")),
                    ("kind", serde_json::Value::from("album")),
                ]),
                cx,
            );
            let source = SelectedSource::new(SourceType::LibraryAlbum, Some(id));
            library.update(cx, |library, cx| library.select(source, cx));
            return;
        }
        SearchPick::SoundCloudTrack { track, results } => {
            crate::telemetry::track(
                library,
                "search_picked",
                crate::telemetry::props([
                    ("mode", serde_json::Value::from("soundcloud")),
                    ("kind", serde_json::Value::from("track")),
                ]),
                cx,
            );
            let ids = integrations
                .update(cx, |int, cx| int.store_soundcloud_search_results(results, cx));
            let source =
                SelectedSource::new(SourceType::Soundcloud, Some(SEARCH_COLLECTION_ID.into()));
            library.update(cx, |library, cx| library.select(source, cx));
            (track, ids)
        }
        SearchPick::Track { track, scoped } => {
            crate::telemetry::track(
                library,
                "search_picked",
                crate::telemetry::props([
                    (
                        "mode",
                        serde_json::Value::from(if scoped { "scope" } else { "all" }),
                    ),
                    ("kind", serde_json::Value::from("track")),
                ]),
                cx,
            );
            if !scoped {
                let mode = library.read(cx).shell().settings.library.mode;
                let source = search::source_for_track(mode, &track);
                library.update(cx, |library, cx| library.select(source, cx));
            }
            let mut ids = source_ids(library.read(cx));
            if !ids.iter().any(|id| id == &track.id) {
                ids.insert(0, track.id.clone());
            }
            (track, ids)
        }
    };
    playback.update(cx, |playback, cx| {
        playback.play_from_list(&track.id, ids, cx)
    });
    // The list reloads for the new source after this update; scroll to the track once it has.
    let tracks = tracks.clone();
    cx.defer(move |cx| {
        tracks.update(cx, |tracks, cx| {
            tracks.reveal(&track.id, true, cx);
        })
    });
}

impl PlayheadApp {
    /// Selects a track in the list and scrolls to it. Prefers the source playback was started
    /// from (`queue.source`) when it still holds the track, so jumping back from elsewhere returns
    /// to the exact folder, subfolder, playlist or collection the song came from. Otherwise stays
    /// in the current list if it holds the track, or falls back to the track's folder / library.
    pub(super) fn show_in_list(&mut self, id: &str, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        let (library, tracks) = (views.library.clone(), views.tracks.clone());
        let queued = queued_source_for(id, &library, &views.integrations, cx);
        let source = if let Some(source) = queued {
            if library.read(cx).shell().selected_source.as_ref() == Some(&source) {
                if !tracks.update(cx, |tracks, cx| tracks.reveal(id, true, cx)) {
                    let id = id.to_string();
                    tracks.update(cx, |tracks, cx| tracks.reveal_when_loaded(&id, cx));
                }
                return;
            }
            source
        } else {
            if tracks.update(cx, |tracks, cx| tracks.reveal(id, true, cx)) {
                return;
            }
            match library.read(cx).store().track(id) {
                Ok(Some(track)) => {
                    let mode = library.read(cx).shell().settings.library.mode;
                    search::source_for_track(mode, &track)
                }
                _ => {
                    let Some(source) =
                        soundcloud_source_for(id, &library, &views.integrations, cx)
                    else {
                        return;
                    };
                    source
                }
            }
        };
        expand_ancestors_for(&source, &library, cx);
        library.update(cx, |library, cx| library.select(source, cx));
        // The list reloads for the new source after this update (a SoundCloud list may still be
        // loading); scroll once it holds the track.
        let id = id.to_string();
        cx.defer(move |cx| tracks.update(cx, |tracks, cx| tracks.reveal_when_loaded(&id, cx)));
    }

    pub(super) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Over Settings, the search key searches the settings.
        if let Some(settings) = self.top_dialog::<SettingsDialog>() {
            settings.update(cx, |settings, cx| settings.focus_search(window, cx));
            return;
        }
        let Ok(views) = &self.views else { return };
        crate::telemetry::track(&views.library, "search_opened", Default::default(), cx);
        let title = scope_title(views.library.read(cx));
        let (library, integrations, playback, tracks) = (
            views.library.clone(),
            views.integrations.clone(),
            views.playback.clone(),
            views.tracks.clone(),
        );
        let on_pick = Rc::new(move |choice: SearchPick, _: &mut Window, cx: &mut App| {
            pick(choice, &library, &integrations, &playback, &tracks, cx)
        });
        let (library, integrations) = (views.library.clone(), views.integrations.clone());
        let dialog =
            cx.new(|cx| SearchDialog::new(library, integrations, title, on_pick, window, cx));
        self.show_dialog(dialog, window, cx);
    }
}

/// The source playback was started from (`queue.source`), if it matches the active library mode
/// and still contains `id`.
fn queued_source_for(
    id: &str,
    library: &Entity<LibraryStore>,
    integrations: &Entity<IntegrationsStore>,
    cx: &App,
) -> Option<SelectedSource> {
    let library = library.read(cx);
    let shell = library.shell();
    let queued = shell.settings.session.queue.source.as_ref()?;
    let mode = shell.settings.library.mode;
    let compatible = match mode {
        LibraryMode::Library => queued.kind != SourceType::Folder,
        LibraryMode::Folder => !matches!(
            queued.kind,
            SourceType::LibraryArtists
                | SourceType::LibraryArtist
                | SourceType::LibraryAlbums
                | SourceType::LibraryAlbum
                | SourceType::LibraryTracks
        ),
    };
    if !compatible {
        return None;
    }
    let show_subfolders = shell.settings.library.show_subfolders;
    let mut candidate = SelectedSource::new(queued.kind, queued.id.clone());
    if queued.kind == SourceType::Folder && show_subfolders {
        candidate.path = queued.path.clone();
    }
    if candidate.kind == SourceType::Soundcloud {
        let cid = candidate.id.as_deref()?;
        let holds = integrations
            .read(cx)
            .soundcloud_tracks_for(cid)
            .is_none_or(|tracks| tracks.iter().any(|t| t.id == id));
        return holds.then_some(candidate);
    }
    let query = source::track_query(&candidate, None, show_subfolders)?;
    let holds = library
        .store()
        .query_track_ids(&query)
        .ok()
        .is_some_and(|ids| ids.iter().any(|item| item == id));
    holds.then_some(candidate)
}

/// Ensures any collapsed ancestor folders above a selected subfolder are expanded in the sidebar.
fn expand_ancestors_for(source: &SelectedSource, library: &Entity<LibraryStore>, cx: &mut App) {
    if source.kind != SourceType::Folder {
        return;
    }
    let Some(target) = source.path.as_deref() else {
        return;
    };
    let ancestors = {
        let library = library.read(cx);
        let shell = library.shell();
        if !shell.settings.library.show_subfolders {
            return;
        }
        let Some(folder) = source.id.as_deref().and_then(|id| shell.folder(id)) else {
            return;
        };
        let Some(tree) = library
            .folder_trees()
            .iter()
            .find(|tree| tree.path == folder.path)
        else {
            return;
        };
        let mut chain = Vec::new();
        if collect_ancestors(tree, target, &mut chain) {
            chain
        } else {
            return;
        }
    };
    if ancestors.is_empty() {
        return;
    }
    let already_expanded = {
        let expanded = &library
            .read(cx)
            .shell()
            .settings
            .session
            .expanded_folder_paths;
        ancestors.iter().all(|path| expanded.contains(path))
    };
    if already_expanded {
        return;
    }
    library.update(cx, |library, cx| {
        library.update_session(cx, |shell| {
            let expanded = &mut shell.settings.session.expanded_folder_paths;
            for path in ancestors {
                if !expanded.contains(&path) {
                    expanded.push(path);
                }
            }
        });
    });
}

fn collect_ancestors(node: &FolderTreeNode, target: &str, out: &mut Vec<String>) -> bool {
    if node.path == target {
        return true;
    }
    for child in &node.children {
        if collect_ancestors(child, target, out) {
            out.push(node.path.clone());
            return true;
        }
    }
    false
}

/// The SoundCloud list to show a SoundCloud track in: the one the queue was started from when
/// it holds the track (or hasn't loaded yet), else any loaded list that holds it.
fn soundcloud_source_for(
    id: &str,
    library: &Entity<LibraryStore>,
    integrations: &Entity<IntegrationsStore>,
    cx: &App,
) -> Option<SelectedSource> {
    let integrations = integrations.read(cx);
    let queued = library
        .read(cx)
        .shell()
        .settings
        .session
        .queue
        .source
        .as_ref()
        .filter(|source| source.kind == SourceType::Soundcloud)
        .and_then(|source| source.id.clone())
        .filter(|cid| {
            integrations
                .soundcloud_tracks_for(cid)
                .is_none_or(|tracks| tracks.iter().any(|t| t.id == id))
        });
    let cid = queued.or_else(|| integrations.soundcloud_collection_holding(id))?;
    Some(SelectedSource::new(SourceType::Soundcloud, Some(cid)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_ancestor_paths_for_nested_subfolder() {
        let tree = FolderTreeNode {
            path: "/music".into(),
            name: "music".into(),
            track_count: 10,
            direct_track_count: 0,
            children: vec![FolderTreeNode {
                path: "/music/house".into(),
                name: "house".into(),
                track_count: 5,
                direct_track_count: 2,
                children: vec![FolderTreeNode {
                    path: "/music/house/deep".into(),
                    name: "deep".into(),
                    track_count: 3,
                    direct_track_count: 3,
                    children: Vec::new(),
                }],
            }],
        };
        let mut ancestors = Vec::new();
        assert!(collect_ancestors(&tree, "/music/house/deep", &mut ancestors));
        assert_eq!(ancestors, vec!["/music/house", "/music"]);
    }
}
