//! Opening the ⌘K search and acting on what was picked (`playSearchResult` in `App.tsx`).

use std::rc::Rc;

use gpui_kit::{App, AppContext, Context, Entity, Window};
use playhead_core::library::TrackQuery;
use playhead_model::records::{SelectedSource, SourceType};
use playhead_model::search;
use playhead_model::soundcloud::SEARCH_COLLECTION_ID;
use playhead_model::source;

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
    /// Selects a track in the list and scrolls to it. When the list on screen doesn't hold it,
    /// switches to the track's folder (or the whole library) first, the way search does; a
    /// SoundCloud track switches to the SoundCloud list it was played from.
    pub(super) fn show_in_list(&mut self, id: &str, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        let (library, tracks) = (views.library.clone(), views.tracks.clone());
        if tracks.update(cx, |tracks, cx| tracks.reveal(id, true, cx)) {
            return;
        }
        let source = match library.read(cx).store().track(id) {
            Ok(Some(track)) => {
                let mode = library.read(cx).shell().settings.library.mode;
                search::source_for_track(mode, &track)
            }
            _ => {
                let Some(source) = soundcloud_source_for(id, &library, &views.integrations, cx)
                else {
                    return;
                };
                source
            }
        };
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
