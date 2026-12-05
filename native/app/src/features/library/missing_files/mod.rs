//! The Missing files dialog: local tracks whose file isn't where the library last saw it,
//! grouped by the folder they went missing from, since files usually move a folder at a time.
//! A folder (or everything) is relinked by pointing at where it went now; one track by picking
//! its file. Relinking keeps the track's id, so playlists, loved, tags, hot cues and play history
//! all follow.
//!
//! Tracks on a drive that isn't connected aren't lost, only unplugged: they are listed apart and
//! never removed. Removing the rest takes a second, confirming click, because it also takes the
//! tracks out of every playlist.

mod matching;
mod view;

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use gpui_kit::{
    Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, PathPromptOptions, Task,
    Window,
};
use playhead_model::actions::Tone;
use playhead_model::records::LibraryTrack;

use super::file_paths::offline_volume;
use crate::stores::{LibraryStore, PlaybackStore};
use matching::{is_remote_path, match_missing_in_folder};

/// How long "Remove…" waits for its confirming click.
const CONFIRM_WINDOW: Duration = Duration::from_secs(4);

pub struct MissingFilesDialog {
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    missing: Vec<LibraryTrack>,
    scanning: bool,
    relinking: bool,
    /// "Remove…" was clicked once and is waiting for its confirmation.
    confirming_remove: bool,
    focus: FocusHandle,
    _task: Option<Task<()>>,
    _confirm_timeout: Option<Task<()>>,
}

impl EventEmitter<DismissEvent> for MissingFilesDialog {}

impl Focusable for MissingFilesDialog {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The folder a missing track was in.
fn folder_of(track: &LibraryTrack) -> String {
    Path::new(&track.path)
        .parent()
        .map(|parent| parent.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl MissingFilesDialog {
    pub fn new(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut this = Self {
            library,
            playback,
            missing: Vec::new(),
            scanning: true,
            relinking: false,
            confirming_remove: false,
            focus,
            _task: None,
            _confirm_timeout: None,
        };
        this.scan(cx);
        this
    }

    fn scan(&mut self, cx: &mut Context<Self>) {
        self.scanning = true;
        cx.notify();
        let db = self.library.read(cx).search_db().clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let missing = cx
                .background_executor()
                .spawn(async move {
                    let all = db.read(|store| store.all_track_paths()).unwrap_or_default();
                    let ids: Vec<String> = all
                        .into_iter()
                        .filter(|(_, path)| !is_remote_path(path) && !Path::new(path).exists())
                        .map(|(id, _)| id)
                        .collect();
                    if ids.is_empty() {
                        return Vec::new();
                    }
                    let mut tracks = db
                        .read(|store| store.tracks_by_ids(&ids))
                        .unwrap_or_default();
                    tracks.sort_by(|a, b| a.path.cmp(&b.path));
                    tracks
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.missing = missing;
                this.scanning = false;
                cx.notify();
            });
        }));
    }

    /// The missing tracks that are on a connected disk (so really missing), by id.
    fn removable_ids(&self) -> Vec<String> {
        self.missing
            .iter()
            .filter(|track| offline_volume(&track.path).is_none())
            .map(|track| track.id.clone())
            .collect()
    }

    /// Asks for the folder the files moved to, then relinks every missing track found there:
    /// all of them, or only those from the folder `only`.
    fn locate_folder(&mut self, only: Option<String>, cx: &mut Context<Self>) {
        if self.relinking || self.missing.is_empty() {
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose the folder the files are in now".into()),
        });
        let targets: Vec<(String, String)> = self
            .missing
            .iter()
            .filter(|track| {
                only.as_ref()
                    .is_none_or(|folder| folder_of(track) == *folder)
            })
            .map(|track| (track.id.clone(), track.path.clone()))
            .collect();
        self._task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(root) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.relinking = true;
                cx.notify();
            });
            let pairs = cx
                .background_executor()
                .spawn(async move { match_missing_in_folder(&targets, &root) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.relinking = false;
                this.relink(pairs, cx);
            });
        }));
    }

    fn locate_single(&mut self, track_id: String, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose the file this track is now".into()),
        });
        self._task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let pairs = vec![(track_id, path.to_string_lossy().into_owned())];
            let _ = this.update(cx, |this, cx| this.relink(pairs, cx));
        }));
    }

    fn relink(&mut self, pairs: Vec<(String, String)>, cx: &mut Context<Self>) {
        if pairs.is_empty() {
            self.library.update(cx, |library, cx| {
                library.toast(
                    "None of the missing files are in that folder".to_string(),
                    Tone::Info,
                    cx,
                );
            });
            cx.notify();
            return;
        }
        let relinked = self
            .library
            .update(cx, |library, cx| library.relink_tracks(&pairs, cx));
        let ids: HashSet<&str> = pairs.iter().map(|(id, _)| id.as_str()).collect();
        self.missing
            .retain(|track| !ids.contains(track.id.as_str()));
        let message = match relinked {
            1 => "Found 1 track".to_string(),
            n => format!("Found {n} tracks"),
        };
        self.library
            .update(cx, |library, cx| library.toast(message, Tone::Success, cx));
        cx.notify();
    }

    /// The footer's Remove: the first click asks, a second within a few seconds removes.
    fn remove_all(&mut self, cx: &mut Context<Self>) {
        if !self.confirming_remove {
            self.confirming_remove = true;
            self._confirm_timeout = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(CONFIRM_WINDOW).await;
                let _ = this.update(cx, |this, cx| {
                    this.confirming_remove = false;
                    cx.notify();
                });
            }));
            cx.notify();
            return;
        }
        self.confirming_remove = false;
        self._confirm_timeout = None;
        let ids = self.removable_ids();
        self.remove_tracks(ids, cx);
    }

    fn remove_tracks(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        let count = ids.len();
        self.playback
            .update(cx, |playback, cx| playback.forget(&ids, cx));
        self.library.update(cx, |library, cx| {
            library.delete_tracks_from_library(&ids, cx);
            let message = match count {
                1 => "Removed 1 missing track from the library".to_string(),
                n => format!("Removed {n} missing tracks from the library"),
            };
            library.toast(message, Tone::Success, cx);
        });
        let ids: HashSet<&str> = ids.iter().map(String::as_str).collect();
        self.missing
            .retain(|track| !ids.contains(track.id.as_str()));
        cx.notify();
    }
}
