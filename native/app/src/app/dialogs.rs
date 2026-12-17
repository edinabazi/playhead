//! Opening dialogs from the root view: the single dialog slot and the sidebar's create, rename,
//! delete and remove dialogs with Electron's wording.

use std::rc::Rc;

use gpui_kit::{
    AnyView, App, AppContext, Context, DismissEvent, Entity, EntityId, EventEmitter, FocusHandle,
    Focusable, Render, Subscription, Window,
};
use playhead_model::actions::{
    create_collection, delete_collection, delete_smart_playlist, remove_from_collection,
    rename_collection, CollectionKind,
};

use super::PlayheadApp;
use crate::features::dialogs::{ChangelogDialog, ConfirmDialog, NameDialog};
use crate::stores::{LibraryStore, PlaybackStore};
use crate::widgets::dialog_motion;

const CHANGELOG_MD: &str = include_str!("../../../../CHANGELOG.md");

/// A dialog on the stack and what it needs to close.
pub(super) struct OpenDialog {
    id: EntityId,
    focus: FocusHandle,
    pub(super) view: AnyView,
    /// Dismissed and playing its exit; drawn but no longer focused.
    closing: bool,
    _subscription: Subscription,
}

impl PlayheadApp {
    /// Whether a dialog of type `V` is open and not already playing its exit, so a second
    /// shortcut press does not stack another copy on top.
    pub(super) fn dialog_open<V: 'static>(&self) -> bool {
        self.dialogs
            .iter()
            .any(|open| !open.closing && open.view.clone().downcast::<V>().is_ok())
    }

    /// The open dialog on top, if it is a `V` and not playing its exit.
    pub(super) fn top_dialog<V: 'static>(&self) -> Option<Entity<V>> {
        self.dialogs
            .iter()
            .rev()
            .find(|open| !open.closing)
            .and_then(|open| open.view.clone().downcast::<V>().ok())
    }

    /// Shows `dialog` over everything until it emits `DismissEvent`, then gives focus back to
    /// the dialog under it, or to the app.
    pub(super) fn show_dialog<V: Render + Focusable + EventEmitter<DismissEvent>>(
        &mut self,
        dialog: Entity<V>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = dialog.entity_id();
        let subscription = cx.subscribe_in(&dialog, window, move |this, dialog, _, window, cx| {
            let Some(open) = this.dialogs.iter_mut().find(|open| open.id == id) else {
                return;
            };
            if open.closing {
                return;
            }
            if crate::widgets::motion::reduced(cx) {
                this.dialogs.retain(|open| open.id != id);
                dialog_motion::set_exiting(id, false, cx);
                match this.dialogs.iter().rev().find(|open| !open.closing) {
                    Some(below) => window.focus(&below.focus, cx),
                    None => window.focus(&this.focus, cx),
                }
                cx.notify();
                return;
            }
            // `AnimatePresence`: the dialog stays until its exit has played.
            open.closing = true;
            dialog_motion::set_exiting(id, true, cx);
            dialog.update(cx, |_, cx| cx.notify());
            match this.dialogs.iter().rev().find(|open| !open.closing) {
                Some(below) => window.focus(&below.focus, cx),
                None => window.focus(&this.focus, cx),
            }
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(dialog_motion::exit_length())
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.dialogs.retain(|open| open.id != id);
                    dialog_motion::set_exiting(id, false, cx);
                    cx.notify();
                });
            })
            .detach();
            cx.notify();
        });
        log::info!("dialog opened");
        self.dialogs.push(OpenDialog {
            id,
            focus: dialog.focus_handle(cx),
            view: AnyView::from(dialog),
            closing: false,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Shows the current version's changelog once right after an update (skipped while onboarding
    /// is open). `PLAYHEAD_SHOW_CHANGELOG=1` (or a version string) previews it on demand.
    pub(super) fn maybe_show_post_update_changelog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = crate::stores::updater::CURRENT_VERSION;
        if let Ok(preview) = std::env::var("PLAYHEAD_SHOW_CHANGELOG") {
            let trimmed = preview.trim();
            if !trimmed.is_empty() && trimmed != "0" {
                let version = if trimmed == "1" { current } else { trimmed };
                self.open_changelog_for(version, None, window, cx);
                return;
            }
        }
        let runtime_path = self.paths.native_runtime();
        if self.onboarding.is_some() {
            let _ = playhead_model::runtime::RuntimeState::update(&runtime_path, |rt| {
                rt.last_seen_version = Some(current.to_string());
            });
            return;
        }
        let runtime = playhead_model::runtime::RuntimeState::load(&runtime_path);
        if playhead_model::changelog::should_show_post_update(
            current,
            runtime.last_seen_version.as_deref(),
            runtime.onboarded.as_deref(),
        ) {
            let mark_seen = Rc::new(move || {
                let _ = playhead_model::runtime::RuntimeState::update(&runtime_path, |rt| {
                    rt.last_seen_version = Some(current.to_string());
                });
            });
            if !self.open_changelog_for(current, Some(mark_seen.clone()), window, cx) {
                mark_seen();
            }
        } else if runtime.last_seen_version.as_deref() != Some(current) {
            let _ = playhead_model::runtime::RuntimeState::update(&runtime_path, |rt| {
                rt.last_seen_version = Some(current.to_string());
            });
        }
    }

    pub(super) fn open_changelog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_changelog_for(crate::stores::updater::CURRENT_VERSION, None, window, cx);
    }

    fn open_changelog_for(
        &mut self,
        version: &str,
        on_dismiss: Option<Rc<dyn Fn()>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.dialog_open::<ChangelogDialog>() {
            return true;
        }
        let Some(notes) = playhead_model::changelog::for_version(CHANGELOG_MD, version) else {
            return false;
        };
        let dialog = cx.new(|cx| ChangelogDialog::new(notes, on_dismiss, window, cx));
        self.show_dialog(dialog, window, cx);
        true
    }

    /// Create Playlist / Create Tag, naming the tracks that will go in.
    pub(super) fn create_collection_dialog(
        &mut self,
        kind: CollectionKind,
        tracks: Vec<(String, String)>,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let noun = match kind {
            CollectionKind::Playlist => "playlist",
            CollectionKind::Tag => "tag",
        };
        let title = match kind {
            CollectionKind::Playlist => "Create Playlist",
            CollectionKind::Tag => "Create Tag",
        };
        let description = match tracks.as_slice() {
            [] => format!("Name the {noun} before adding it to Playhead."),
            [(_, title)] if !title.is_empty() => {
                format!("Name the {noun}. {title} will be added to it.")
            }
            [_] => format!("Name the {noun}. 1 track will be added to it."),
            many => format!(
                "Name the {noun}. {} tracks will be added to it.",
                many.len()
            ),
        };
        let ids: Vec<String> = tracks.into_iter().map(|(id, _)| id).collect();
        let library = views.library.clone();
        let accept = Rc::new(move |name: String, _: &mut Window, cx: &mut App| {
            let count = ids.len();
            library.update(cx, |library, cx| {
                library.update(cx, |shell| {
                    create_collection(shell, kind, &name, &ids, select)
                })
            });
            match kind {
                CollectionKind::Playlist => crate::telemetry::track(
                    &library,
                    "playlist_created",
                    crate::telemetry::props([
                        ("from_track", serde_json::Value::Bool(count > 0)),
                        ("track_count", serde_json::Value::from(count)),
                    ]),
                    cx,
                ),
                CollectionKind::Tag => {
                    crate::telemetry::track(&library, "tag_created", Default::default(), cx)
                }
            }
        });
        let dialog =
            cx.new(|cx| NameDialog::new(title, description, "Create", "", accept, window, cx));
        self.show_dialog(dialog, window, cx);
    }

    pub(super) fn rename_collection_dialog(
        &mut self,
        kind: CollectionKind,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let shell = views.library.read(cx).shell();
        let list = match kind {
            CollectionKind::Playlist => &shell.playlists,
            CollectionKind::Tag => &shell.tags,
        };
        let Some(current) = list
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.name.clone())
        else {
            return;
        };
        let (title, description) = match kind {
            CollectionKind::Playlist => ("Rename Playlist", "Update the playlist name."),
            CollectionKind::Tag => ("Rename Tag", "Update the tag name."),
        };
        let (library, id) = (views.library.clone(), id.to_string());
        let accept = Rc::new(move |name: String, _: &mut Window, cx: &mut App| {
            library.update(cx, |library, cx| {
                library.update(cx, |shell| rename_collection(shell, kind, &id, &name))
            });
        });
        let dialog = cx
            .new(|cx| NameDialog::new(title, description, "Rename", &current, accept, window, cx));
        self.show_dialog(dialog, window, cx);
    }

    /// Delete Playlist / Delete Tag. An empty one goes without asking, as in Electron.
    pub(super) fn delete_collection_dialog(
        &mut self,
        kind: CollectionKind,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let shell = views.library.read(cx).shell();
        let list = match kind {
            CollectionKind::Playlist => &shell.playlists,
            CollectionKind::Tag => &shell.tags,
        };
        let Some(item) = list.iter().find(|item| item.id == id) else {
            return;
        };
        let (name, empty) = (item.name.clone(), item.track_ids.is_empty());
        let (library, id) = (views.library.clone(), id.to_string());
        let delete = move |cx: &mut App| {
            library.update(cx, |library, cx| {
                library.update(cx, |shell| delete_collection(shell, kind, &id))
            });
        };
        if empty {
            delete(cx);
            return;
        }
        let (description, label) = match kind {
            CollectionKind::Playlist => (
                "This removes the playlist from Playhead. Your music files will stay where they are.",
                "Delete Playlist",
            ),
            CollectionKind::Tag => (
                "This removes the tag from Playhead. Your music files will stay where they are.",
                "Delete Tag",
            ),
        };
        let accept = Rc::new(move |_: (), _: &mut Window, cx: &mut App| delete(cx));
        let title = format!("Delete {name}?");
        let dialog = cx.new(|cx| ConfirmDialog::new(title, description, label, accept, window, cx));
        self.show_dialog(dialog, window, cx);
    }

    pub(super) fn create_soundcloud_playlist_dialog(
        &mut self,
        track_ids: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let description = match track_ids.len() {
            0 => "Name the new private playlist on SoundCloud.".to_string(),
            1 => "Name the new private SoundCloud playlist. 1 track will be added.".to_string(),
            n => format!("Name the new private SoundCloud playlist. {n} tracks will be added."),
        };
        let integrations = views.integrations.clone();
        let accept = Rc::new(move |name: String, _: &mut Window, cx: &mut App| {
            let ids = track_ids.clone();
            integrations.update(cx, |store, cx| {
                store.create_soundcloud_playlist(name, ids, cx)
            });
        });
        let dialog = cx.new(|cx| {
            NameDialog::new(
                "Create SoundCloud Playlist",
                description,
                "Create",
                "",
                accept,
                window,
                cx,
            )
        });
        self.show_dialog(dialog, window, cx);
    }

    pub(super) fn rename_soundcloud_playlist_dialog(
        &mut self,
        collection_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let Some(current) = views
            .integrations
            .read(cx)
            .soundcloud_collection_title(collection_id)
            .map(str::to_string)
        else {
            return;
        };
        let (integrations, cid) = (views.integrations.clone(), collection_id.to_string());
        let accept = Rc::new(move |name: String, _: &mut Window, cx: &mut App| {
            integrations.update(cx, |store, cx| {
                store.rename_soundcloud_playlist(cid.clone(), name, cx)
            });
        });
        let dialog = cx.new(|cx| {
            NameDialog::new(
                "Rename SoundCloud Playlist",
                "Update the playlist name on SoundCloud.",
                "Rename",
                &current,
                accept,
                window,
                cx,
            )
        });
        self.show_dialog(dialog, window, cx);
    }

    pub(super) fn delete_soundcloud_playlist_dialog(
        &mut self,
        collection_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let Some(name) = views
            .integrations
            .read(cx)
            .soundcloud_collection_title(collection_id)
            .map(str::to_string)
        else {
            return;
        };
        let (integrations, cid) = (views.integrations.clone(), collection_id.to_string());
        let accept = Rc::new(move |_: (), _: &mut Window, cx: &mut App| {
            integrations.update(cx, |store, cx| {
                store.delete_soundcloud_playlist(cid.clone(), cx)
            });
        });
        let dialog = cx.new(|cx| {
            ConfirmDialog::new(
                format!("Delete {name}?"),
                "This permanently deletes the playlist from your SoundCloud account.",
                "Delete Playlist",
                accept,
                window,
                cx,
            )
        });
        self.show_dialog(dialog, window, cx);
    }

    pub(super) fn delete_smart_playlist_dialog(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let shell = views.library.read(cx).shell();
        let Some(name) = shell
            .smart_playlists
            .iter()
            .find(|playlist| playlist.id == id)
            .map(|playlist| playlist.name.clone())
        else {
            return;
        };
        let (library, id) = (views.library.clone(), id.to_string());
        let accept = Rc::new(move |_: (), _: &mut Window, cx: &mut App| {
            library.update(cx, |library, cx| {
                library.update(cx, |shell| delete_smart_playlist(shell, &id))
            });
        });
        let dialog = cx.new(|cx| {
            ConfirmDialog::new(
                format!("Delete {name}?"),
                "This removes the smart playlist. Your tracks stay in your library.",
                "Delete Playlist",
                accept,
                window,
                cx,
            )
        });
        self.show_dialog(dialog, window, cx);
    }

    pub(super) fn remove_folder_dialog(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let shell = views.library.read(cx).shell();
        let Some(name) = shell
            .folders
            .iter()
            .find(|folder| folder.id == id)
            .map(|folder| folder.name.clone())
        else {
            return;
        };
        let (library, playback, id) = (
            views.library.clone(),
            views.playback.clone(),
            id.to_string(),
        );
        let accept = Rc::new(move |_: (), _: &mut Window, cx: &mut App| {
            remove_folder(&library, &playback, &id, cx)
        });
        let dialog = cx.new(|cx| {
            ConfirmDialog::new(
                format!("Remove {name}?"),
                "This removes the folder from Playhead. If any of its tracks are in playlists, \
                 they will be removed from those playlists too. Your music files will stay where \
                 they are.",
                "Remove Folder",
                accept,
                window,
                cx,
            )
        });
        self.show_dialog(dialog, window, cx);
    }
}

impl PlayheadApp {
    pub(super) fn remove_cue_points_dialog(
        &mut self,
        id: String,
        title: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let library = views.library.clone();
        let count = library.read(cx).shell().markers(&id).len();
        if count == 0 {
            return;
        }
        let track = if title.is_empty() {
            "this track".to_string()
        } else {
            format!("“{title}”")
        };
        let accept = Rc::new(move |_: (), _: &mut Window, cx: &mut App| {
            library.update(cx, |library, cx| {
                library.update(cx, |shell| {
                    playhead_model::actions::remove_cue_points(shell, &id)
                })
            })
        });
        let points = playhead_model::format::count(count as u64, "cue point", "cue points");
        let dialog = cx.new(|cx| {
            ConfirmDialog::new(
                format!("Remove {points}?"),
                format!(
                    "This removes all cue points, including named markers, from {track}. \
                     This can’t be undone."
                ),
                "Remove Cue Points",
                accept,
                window,
                cx,
            )
        });
        self.show_dialog(dialog, window, cx);
    }

    /// "Remove N tracks?" before taking several tracks out of a playlist.
    pub(super) fn remove_tracks_dialog(
        &mut self,
        ids: Vec<String>,
        playlist_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let library = views.library.clone();
        let Some(name) = library
            .read(cx)
            .shell()
            .playlists
            .iter()
            .find(|playlist| playlist.id == playlist_id)
            .map(|playlist| playlist.name.clone())
        else {
            return;
        };
        let count = ids.len();
        let accept = Rc::new(move |_: (), _: &mut Window, cx: &mut App| {
            library.update(cx, |library, cx| {
                library.update(cx, |shell| {
                    remove_from_collection(shell, CollectionKind::Playlist, &playlist_id, &ids)
                })
            })
        });
        let dialog = cx.new(|cx| {
            ConfirmDialog::new(
                format!("Remove {count} tracks?"),
                format!(
                    "This removes the selected tracks from {name}. Your music files will stay \
                     where they are."
                ),
                "Remove Tracks",
                accept,
                window,
                cx,
            )
        });
        self.show_dialog(dialog, window, cx);
    }
}

fn remove_folder(
    library: &Entity<LibraryStore>,
    playback: &Entity<PlaybackStore>,
    id: &str,
    cx: &mut App,
) {
    let removed = library.update(cx, |library, cx| library.remove_folder(id, cx));
    playback.update(cx, |playback, cx| playback.forget(&removed, cx));
}
