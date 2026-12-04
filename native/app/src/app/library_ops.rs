//! Library operations that need the file system or a file picker: adding folders, rescanning,
//! backups and finding duplicates.

use gpui_kit::{AppContext, Context, Window};
use playhead_model::actions::Tone;

use super::PlayheadApp;
use crate::features::library::DuplicatesDialog;

impl PlayheadApp {
    fn not_yet(&self, what: &str, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        let text = format!("{what} is not in this build yet.");
        views
            .toasts
            .update(cx, |toasts, cx| toasts.message(text, Tone::Info, cx));
    }

    pub(super) fn add_folder(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.not_yet("Adding folders", cx);
    }

    pub(super) fn rescan_library(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.not_yet("Rebuilding the library index", cx);
    }

    pub(super) fn export_backup(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.not_yet("Exporting a backup", cx);
    }

    pub(super) fn import_backup(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.not_yet("Importing a backup", cx);
    }

    pub(super) fn open_duplicates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        let (library, playback) = (views.library.clone(), views.playback.clone());
        let dialog = cx.new(|cx| DuplicatesDialog::new(&library, playback, window, cx));
        self.show_dialog(dialog, window, cx);
    }
}
