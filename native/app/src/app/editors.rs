//! Opening the editors: the smart playlist editor and the metadata editor.

use std::rc::Rc;

use std::path::Path;

use gpui_kit::{App, AppContext, Context, Entity, Window};
use playhead_core::tags::{read_track_tags, write_track_tags, Picture};
use playhead_model::actions::{save_smart_playlist, SmartPlaylistDraft};
use playhead_model::metadata::{can_save, MetadataForm, SAVE_UNSUPPORTED};
use playhead_model::records::LibraryTrack;
use playhead_model::scan::read_track;

use super::PlayheadApp;
use crate::features::dialogs::SmartPlaylistDialog;
use crate::features::metadata::{MetadataDialog, SaveMetadata};
use crate::stores::LibraryStore;

/// Writes the edited tags of `track` and stores the track read back from the file.
fn save_metadata(
    library: &Entity<LibraryStore>,
    track: &LibraryTrack,
    form: MetadataForm,
    picture: Option<Picture>,
    cx: &mut App,
) -> Result<(), String> {
    let path = Path::new(&track.path);
    if !can_save(&track.path) {
        return Err(SAVE_UNSUPPORTED.into());
    }
    let previous = read_track_tags(path, false).map_err(|error| format!("{error:?}"))?;
    let changes = form.changes(&MetadataForm::from_tags(&previous), picture);
    if !changes.is_empty() {
        write_track_tags(path, &changes).map_err(|error| error.to_string())?;
    }
    let artwork_dir = library.read(cx).paths().artwork();
    let updated = read_track(path, &track.folder_id, &artwork_dir, Some(track))
        .map_err(|error| error.to_string())?;
    library.update(cx, |library, cx| library.save_track(updated, cx));
    Ok(())
}

impl PlayheadApp {
    pub(super) fn metadata_dialog(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let library = views.library.clone();
        let track = match library.read(cx).store().track(id) {
            Ok(Some(track)) => track,
            _ => return,
        };
        let on_save: SaveMetadata = Rc::new(move |track, form, picture, cx| {
            save_metadata(&library, track, form, picture, cx)
        });
        let dialog = cx.new(|cx| MetadataDialog::new(track, on_save, window, cx));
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
                saving.update(cx, |library, cx| {
                    library.update(cx, |shell| save_smart_playlist(shell, id.as_deref(), draft))
                });
            },
        );
        let dialog = cx.new(|cx| SmartPlaylistDialog::new(library, initial, accept, window, cx));
        self.show_dialog(dialog, window, cx);
    }
}
