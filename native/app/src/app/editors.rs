//! Opening the editors: the smart playlist editor and the metadata editor.

use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;

use gpui_kit::{App, AppContext, Context, Entity, Window};
use playhead_core::tags::{read_track_tags, write_track_tags, Picture};
use playhead_model::actions::{save_smart_playlist, SmartPlaylistDraft, Tone};
use playhead_model::metadata::{can_save, MetadataField, MetadataForm, SAVE_UNSUPPORTED};
use playhead_model::records::LibraryTrack;
use playhead_model::scan::read_track;

use super::PlayheadApp;
use crate::features::dialogs::SmartPlaylistDialog;
use crate::features::metadata::{MetadataDialog, SaveMetadata};
use crate::stores::LibraryStore;

/// Writes edited tags for one or more tracks and reloads them from disk.
fn save_metadata(
    library: &Entity<LibraryStore>,
    tracks: &[LibraryTrack],
    form: MetadataForm,
    edited_fields: HashSet<MetadataField>,
    picture: Option<Picture>,
    cx: &mut App,
) -> Result<(), String> {
    let is_batch = tracks.len() > 1;
    let artwork_dir = library.read(cx).paths().artwork();
    let mut updated_count = 0usize;
    let mut first_err: Option<String> = None;

    for track in tracks {
        let path = Path::new(&track.path);
        if !can_save(&track.path) {
            if !is_batch {
                return Err(SAVE_UNSUPPORTED.into());
            }
            continue;
        }
        let previous = match read_track_tags(path, false) {
            Ok(tags) => tags,
            Err(error) => {
                first_err.get_or_insert_with(|| format!("{error:?}"));
                continue;
            }
        };
        let prev_form = MetadataForm::from_tags(&previous);
        let target_form = if is_batch {
            let mut merged = prev_form.clone();
            for &field in &edited_fields {
                merged.set(field, form.get(field).to_string());
            }
            merged
        } else {
            form.clone()
        };
        let changes = target_form.changes(&prev_form, picture.clone());
        if !changes.is_empty() {
            if let Err(error) = write_track_tags(path, &changes) {
                first_err.get_or_insert_with(|| error.to_string());
                continue;
            }
        }
        match read_track(path, &track.folder_id, &artwork_dir, Some(track)) {
            Ok(updated) => {
                library.update(cx, |library, cx| library.save_track(updated, cx));
                updated_count += 1;
            }
            Err(error) => {
                first_err.get_or_insert_with(|| error.to_string());
            }
        }
    }

    if let Some(error) = first_err {
        if updated_count == 0 {
            return Err(error);
        }
    }
    if is_batch && updated_count > 0 {
        library.update(cx, |lib, cx| {
            lib.toast(
                format!(
                    "Updated metadata for {updated_count} {}.",
                    if updated_count == 1 { "track" } else { "tracks" }
                ),
                Tone::Success,
                cx,
            )
        });
    }
    Ok(())
}

impl PlayheadApp {
    pub(super) fn metadata_dialog(
        &mut self,
        ids: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let library = views.library.clone();
        let tracks: Vec<LibraryTrack> = ids
            .iter()
            .filter_map(|id| library.read(cx).store().track(id).ok().flatten())
            .collect();
        if tracks.is_empty() {
            return;
        }
        let on_save: SaveMetadata = Rc::new(move |tracks, form, edited, picture, cx| {
            crate::telemetry::track(
                &library,
                "metadata_saved",
                crate::telemetry::props([("track_count", serde_json::Value::from(tracks.len()))]),
                cx,
            );
            save_metadata(&library, tracks, form, edited, picture, cx)
        });
        let dialog = cx.new(|cx| MetadataDialog::new(tracks, on_save, window, cx));
        self.show_dialog(dialog, window, cx);
    }

    /// New Smart Playlist, or Edit Smart Playlist when `id` names one.
    pub(super) fn smart_playlist_dialog(
        &mut self,
        id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let library = views.library.clone();
        let initial = id.as_ref().and_then(|id| {
            library
                .read(cx)
                .shell()
                .smart_playlists
                .iter()
                .find(|playlist| &playlist.id == id)
                .map(SmartPlaylistDraft::from_playlist)
        });
        if id.is_some() && initial.is_none() {
            return;
        }
        let saving = library.clone();
        let accept = Rc::new(
            move |draft: SmartPlaylistDraft, _: &mut Window, cx: &mut App| {
                let id = id.clone();
                if id.is_none() {
                    crate::telemetry::track(
                        &saving,
                        "smart_playlist_created",
                        crate::telemetry::props([(
                            "rule_count",
                            serde_json::Value::from(draft.leaf_rules().len()),
                        )]),
                        cx,
                    );
                }
                saving.update(cx, |library, cx| {
                    library.update(cx, |shell| save_smart_playlist(shell, id.as_deref(), draft))
                });
            },
        );
        let dialog = cx.new(|cx| SmartPlaylistDialog::new(library, initial, accept, window, cx));
        self.show_dialog(dialog, window, cx);
    }
}
