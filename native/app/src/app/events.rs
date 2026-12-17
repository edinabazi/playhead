//! What the root view does with the events its stores and views send.

use gpui_kit::{Context, Entity, Window};
use playhead_model::actions::{CollectionKind, Toast, Tone};

use super::PlayheadApp;
use crate::features::sidebar::{Sidebar, SidebarEvent};
use crate::features::tracks::{TrackList, TrackListEvent};
use crate::stores::playback::QueuePosition;
use crate::stores::toasts::ToastKind;
use crate::stores::{
    IntegrationsEvent, IntegrationsStore, LibraryEvent, LibraryStore, PlaybackEvent, PlaybackStore,
    UpdaterEvent, UpdaterStore,
};

impl PlayheadApp {
    pub(super) fn on_library(
        &mut self,
        library: Entity<LibraryStore>,
        event: &LibraryEvent,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let LibraryEvent::Toast(toast) = event else {
            return;
        };
        let kind = match toast {
            Toast::Message { text, tone } => ToastKind::Message {
                text: text.clone(),
                tone: *tone,
            },
            Toast::Track {
                action,
                track_id,
                detail,
            } => match library.read(cx).store().track(track_id) {
                Ok(Some(track)) => ToastKind::Track {
                    action: action.clone(),
                    track: Box::new(track),
                    detail: detail.clone(),
                },
                _ => ToastKind::Message {
                    text: action.clone(),
                    tone: Tone::Success,
                },
            },
        };
        views.toasts.update(cx, |toasts, cx| toasts.push(kind, cx));
    }

    pub(super) fn on_integrations(
        &mut self,
        _: Entity<IntegrationsStore>,
        event: &IntegrationsEvent,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        match event {
            IntegrationsEvent::Toast { text, tone } => {
                views
                    .toasts
                    .update(cx, |toasts, cx| toasts.message(text.clone(), *tone, cx));
            }
            IntegrationsEvent::PlaySoundCloudStation {
                start_id,
                track_ids,
            } => {
                let ids = track_ids.clone();
                views
                    .playback
                    .update(cx, |playback, cx| playback.play_from_list(start_id, ids, cx));
            }
            IntegrationsEvent::SoundCloudTracksUpdated(_) => {}
        }
    }

    pub(super) fn on_updater(
        &mut self,
        _: Entity<UpdaterStore>,
        event: &UpdaterEvent,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let UpdaterEvent::Toast { text, tone } = event;
        views
            .toasts
            .update(cx, |toasts, cx| toasts.message(text.clone(), *tone, cx));
    }

    pub(super) fn on_sidebar(
        &mut self,
        _: &Entity<Sidebar>,
        event: &SidebarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        match event {
            SidebarEvent::CreatePlaylist => {
                self.create_collection_dialog(CollectionKind::Playlist, Vec::new(), true, window, cx)
            }
            SidebarEvent::SaveQueueAsPlaylist(ids) => {
                let tracks = self.tracks_with_titles(ids, cx);
                self.create_collection_dialog(CollectionKind::Playlist, tracks, true, window, cx)
            }
            SidebarEvent::CreateTag => {
                self.create_collection_dialog(CollectionKind::Tag, Vec::new(), true, window, cx)
            }
            SidebarEvent::RenamePlaylist(id) => {
                self.rename_collection_dialog(CollectionKind::Playlist, id, window, cx)
            }
            SidebarEvent::RenameTag(id) => {
                self.rename_collection_dialog(CollectionKind::Tag, id, window, cx)
            }
            SidebarEvent::DeletePlaylist(id) => {
                self.delete_collection_dialog(CollectionKind::Playlist, id, window, cx)
            }
            SidebarEvent::DeleteTag(id) => {
                self.delete_collection_dialog(CollectionKind::Tag, id, window, cx)
            }
            SidebarEvent::CreateSoundCloudPlaylist => {
                self.create_soundcloud_playlist_dialog(Vec::new(), window, cx)
            }
            SidebarEvent::RenameSoundCloudPlaylist(id) => {
                self.rename_soundcloud_playlist_dialog(id, window, cx)
            }
            SidebarEvent::DeleteSoundCloudPlaylist(id) => {
                self.delete_soundcloud_playlist_dialog(id, window, cx)
            }
            SidebarEvent::DeleteSmartPlaylist(id) => {
                self.delete_smart_playlist_dialog(id, window, cx)
            }
            SidebarEvent::RemoveFolder(id) => self.remove_folder_dialog(id, window, cx),
            SidebarEvent::CreateSmartPlaylist => self.smart_playlist_dialog(None, window, cx),
            SidebarEvent::EditSmartPlaylist(id) => {
                self.smart_playlist_dialog(Some(id.clone()), window, cx)
            }
            SidebarEvent::OpenSearch => self.open_search(window, cx),
            SidebarEvent::OpenSettings => self.open_settings(window, cx),
            SidebarEvent::ToggleQueue => views
                .playback
                .update(cx, |playback, cx| playback.toggle_queue_panel(cx)),
            SidebarEvent::AddFolder => self.add_folder(window, cx),
            SidebarEvent::ImportPlaylist => self.import_playlist(window, cx),
            SidebarEvent::ExportPlaylist(id, format) => {
                self.export_playlist(id.clone(), *format, window, cx)
            }
        }
    }

    pub(super) fn on_playback(
        &mut self,
        _: Entity<PlaybackStore>,
        event: &PlaybackEvent,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        match event {
            PlaybackEvent::TrackChanged(id) => {
                views
                    .tracks
                    .update(cx, |tracks, cx| tracks.reveal(id, false, cx));
            }
            PlaybackEvent::SleepStopped => views.toasts.update(cx, |toasts, cx| {
                toasts.message("Sleep timer stopped playback.", Tone::Info, cx)
            }),
        }
    }

    pub(super) fn on_tracks(
        &mut self,
        _: &Entity<TrackList>,
        event: &TrackListEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        match event {
            TrackListEvent::Play { id, list } => {
                let list = list.clone();
                views
                    .playback
                    .update(cx, |playback, cx| playback.play_from_list(id, list, cx))
            }
            TrackListEvent::PlayNext(ids) => views.playback.update(cx, |playback, cx| {
                playback.add_to_queue(ids, QueuePosition::Next, cx)
            }),
            TrackListEvent::PlayLater(ids) => views.playback.update(cx, |playback, cx| {
                playback.add_to_queue(ids, QueuePosition::Later, cx)
            }),
            TrackListEvent::Metadata(ids) => self.metadata_dialog(ids, window, cx),
            TrackListEvent::Spectrogram(id) => self.open_spectrogram(id, window, cx),
            TrackListEvent::ShowInList(id) => self.show_in_list(id, cx),
            TrackListEvent::RemoveCuePoints(id) => {
                if let Some((id, title)) =
                    self.tracks_with_titles(std::slice::from_ref(id), cx).pop()
                {
                    self.remove_cue_points_dialog(id, &title, window, cx);
                }
            }
            TrackListEvent::RemoveFromPlaylist { ids, playlist_id } => {
                self.remove_tracks_dialog(ids.clone(), playlist_id.clone(), window, cx)
            }
            TrackListEvent::CreateCollection { kind, ids } => {
                let tracks = self.tracks_with_titles(ids, cx);
                self.create_collection_dialog(*kind, tracks, false, window, cx)
            }
            TrackListEvent::CreateSoundCloudPlaylist(ids) => {
                self.create_soundcloud_playlist_dialog(ids.clone(), window, cx)
            }
        }
    }

    fn tracks_with_titles(&self, ids: &[String], cx: &Context<Self>) -> Vec<(String, String)> {
        let Ok(views) = &self.views else {
            return Vec::new();
        };
        let library = views.library.read(cx);
        let integrations = views.integrations.read(cx);
        ids.iter()
            .map(|id| {
                let title = library
                    .store()
                    .track(id)
                    .ok()
                    .flatten()
                    .map(|t| t.display_title().to_string())
                    .or_else(|| {
                        integrations
                            .soundcloud_track(id)
                            .map(|t| t.display_title().to_string())
                    })
                    .unwrap_or_default();
                (id.clone(), title)
            })
            .collect()
    }
}
