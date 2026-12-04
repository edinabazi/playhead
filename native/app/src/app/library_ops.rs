//! Library operations that need the file system or a file picker: adding folders (picked or
//! dropped), rescanning, backups and finding duplicates.

use std::path::PathBuf;

use gpui_kit::{AppContext, Context, Entity, PathPromptOptions, Window};
use playhead_model::actions::Tone;
use playhead_model::scan::METADATA_VERSION;

use super::PlayheadApp;
use crate::features::library::DuplicatesDialog;
use crate::stores::toasts::ToastKind;
use crate::stores::{ScanEvent, ScanKind, ScanStore};

impl PlayheadApp {
    fn toast(&self, text: impl Into<String>, tone: Tone, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        views
            .toasts
            .update(cx, |toasts, cx| toasts.message(text, tone, cx));
    }

    pub(super) fn not_yet(&self, what: &str, cx: &mut Context<Self>) {
        self.toast(format!("{what} is not in this build yet."), Tone::Info, cx);
    }

    /// Opens the folder picker ("Add music folder") and scans what was picked.
    pub(super) fn add_folder(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| this.add_folder_paths(paths, cx));
        })
        .detach();
    }

    /// Scans folders dropped on the window. Files are ignored; Electron only takes folders.
    pub(super) fn add_folder_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        let folders: Vec<String> = paths
            .iter()
            .filter(|path| path.is_dir())
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        if folders.is_empty() {
            self.toast("Drop folders that contain audio files.", Tone::Error, cx);
            return;
        }
        views
            .scan
            .update(cx, |scan, cx| scan.scan(folders, ScanKind::Add, cx));
    }

    pub(super) fn rescan_library(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.rescan(ScanKind::Rebuild, cx);
    }

    fn rescan(&mut self, kind: ScanKind, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        let paths: Vec<String> = views
            .library
            .read(cx)
            .shell()
            .folders
            .iter()
            .map(|folder| folder.path.clone())
            .collect();
        if paths.is_empty() {
            if kind == ScanKind::Rebuild {
                self.toast("Library index rebuilt.", Tone::Success, cx);
            }
            return;
        }
        views.scan.update(cx, |scan, cx| scan.scan(paths, kind, cx));
    }

    /// Electron rescans at launch when the setting is on or a folder was read by an older
    /// scanner.
    pub(super) fn rescan_on_launch(&mut self, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        let shell = views.library.read(cx).shell();
        let stale = shell
            .folders
            .iter()
            .any(|folder| folder.metadata_version != Some(METADATA_VERSION));
        if shell.settings.library.rescan_on_launch || stale {
            self.rescan(ScanKind::Rescan, cx);
        }
    }

    pub(super) fn on_scan(
        &mut self,
        _: Entity<ScanStore>,
        event: &ScanEvent,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        match event {
            ScanEvent::FolderAdded { name, tracks } => {
                let kind = ToastKind::Folder {
                    name: name.clone(),
                    tracks: *tracks,
                };
                views.toasts.update(cx, |toasts, cx| toasts.push(kind, cx));
            }
            ScanEvent::Failed(message) => self.toast(message.clone(), Tone::Error, cx),
            ScanEvent::Finished(ScanKind::Rebuild) => {
                self.toast("Library index rebuilt.", Tone::Success, cx)
            }
            ScanEvent::Finished(_) => {}
        }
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
