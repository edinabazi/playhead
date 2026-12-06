//! Library operations that need the file system or a file picker: adding folders (picked or
//! dropped), rescanning, backups and finding duplicates.

use std::path::PathBuf;

use gpui_kit::{AppContext, Context, Entity, PathPromptOptions, Window};
use playhead_model::actions::Tone;
use playhead_model::backup;
use playhead_model::paths::documents_dir;
use playhead_model::scan::METADATA_VERSION;

use super::PlayheadApp;
use crate::features::library::{
    DuplicatesDialog, LosslessCheckDialog, MissingFilesDialog, SpectrogramDialog,
};
use crate::stores::toasts::ToastKind;
use crate::stores::{ScanEvent, ScanKind, ScanStore};

impl PlayheadApp {
    fn toast(&self, text: impl Into<String>, tone: Tone, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        views
            .toasts
            .update(cx, |toasts, cx| toasts.message(text, tone, cx));
    }

    pub(super) fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        self.toast("Checking for updates…", Tone::Info, cx);
        let current = env!("CARGO_PKG_VERSION").to_string();
        let ua_version = current.clone();
        let task = cx.background_executor().spawn(async move {
            let req = playhead_core::http_client::HttpRequest::get(
                "https://api.github.com/repos/edinabazi/playhead/releases/latest",
            )
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", format!("Playhead/{ua_version}"))
            .timeout(std::time::Duration::from_secs(10));
            let resp = playhead_core::http_client::send(&req).map_err(|e| e.to_string())?;
            if resp.status == 404 {
                return Ok::<_, String>(None);
            }
            if resp.status >= 400 {
                return Err(format!("GitHub returned HTTP {}", resp.status));
            }
            let body: serde_json::Value =
                serde_json::from_slice(&resp.body).map_err(|e| e.to_string())?;
            let tag = body
                .get("tag_name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim_start_matches('v')
                .to_string();
            let url = body
                .get("html_url")
                .and_then(|v| v.as_str())
                .unwrap_or("https://github.com/edinabazi/playhead/releases/latest")
                .to_string();
            Ok(Some((tag, url)))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(Some((latest, url)))
                    if !latest.is_empty() && is_newer_version(&latest, &current) =>
                {
                    if let Ok(views) = &this.views {
                        crate::telemetry::track(
                            &views.library,
                            "update_checked",
                            crate::telemetry::props([("available", serde_json::Value::Bool(true))]),
                            cx,
                        );
                    }
                    this.toast(
                        format!("Playhead v{latest} is available — opening release page."),
                        Tone::Success,
                        cx,
                    );
                    cx.open_url(&url);
                }
                Ok(_) => {
                    if let Ok(views) = &this.views {
                        crate::telemetry::track(
                            &views.library,
                            "update_checked",
                            crate::telemetry::props([(
                                "available",
                                serde_json::Value::Bool(false),
                            )]),
                            cx,
                        );
                    }
                    this.toast(
                        format!("You're up to date (Playhead v{current})."),
                        Tone::Success,
                        cx,
                    );
                }
                Err(err) => this.toast(
                    format!("Could not check for updates: {err}"),
                    Tone::Error,
                    cx,
                ),
            });
        })
        .detach();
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
                crate::telemetry::track(
                    &views.library,
                    "folder_added",
                    crate::telemetry::props([("track_count", serde_json::Value::from(*tracks))]),
                    cx,
                );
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

    /// Saves the whole library, tracks included, as one JSON file.
    pub(super) fn export_backup(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        let library = views.library.clone();
        let target = cx.prompt_for_new_path(&documents_dir(), Some(backup::FILE_NAME));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(target))) = target.await else {
                let _ = this.update(cx, |this, cx| {
                    this.toast("Export canceled.", Tone::Info, cx)
                });
                return;
            };
            // Write waiting session changes first so the file has the latest state.
            let compact = library.update(cx, |library, cx| {
                library.flush(cx);
                library.store().export_json()
            });
            let written = match compact {
                Ok(compact) => {
                    cx.background_executor()
                        .spawn(async move {
                            std::fs::write(target, backup::pretty(&compact))
                                .map_err(|e| e.to_string())
                        })
                        .await
                }
                Err(error) => Err(error.to_string()),
            };
            let _ = this.update(cx, |this, cx| match written {
                Ok(()) => {
                    if let Ok(views) = &this.views {
                        crate::telemetry::track(
                            &views.library,
                            "backup_exported",
                            Default::default(),
                            cx,
                        );
                    }
                    this.toast("Library backup exported.", Tone::Success, cx);
                }
                Err(error) => this.toast(
                    format!("Could not export the backup: {error}"),
                    Tone::Error,
                    cx,
                ),
            });
        })
        .detach();
    }

    /// Replaces the whole library with a backup file, after stopping playback.
    pub(super) fn import_backup(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                let _ = this.update(cx, |this, cx| {
                    this.toast("Import canceled.", Tone::Info, cx)
                });
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let parsed = cx
                .background_executor()
                .spawn(async move {
                    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
                    backup::parse(&text).map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| this.finish_backup_import(parsed, cx));
        })
        .detach();
    }

    fn finish_backup_import(
        &mut self,
        parsed: Result<backup::ImportedBackup, String>,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let (library, playback) = (views.library.clone(), views.playback.clone());
        let backup = match parsed {
            Ok(backup) => backup,
            Err(error) => {
                return self.toast(
                    format!("Could not import the backup: {error}"),
                    Tone::Error,
                    cx,
                )
            }
        };
        playback.update(cx, |playback, cx| {
            let current: Vec<String> = playback.status().track_id.iter().cloned().collect();
            playback.forget(&current, cx);
        });
        match library.update(cx, |library, cx| library.import_backup(backup, cx)) {
            Ok(()) => {
                crate::telemetry::track(&library, "backup_imported", Default::default(), cx);
                self.toast("Library backup imported.", Tone::Success, cx);
            }
            Err(error) => self.toast(
                format!("Could not import the backup: {error}"),
                Tone::Error,
                cx,
            ),
        }
    }

    pub(super) fn open_duplicates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        crate::telemetry::track(
            &views.library,
            "health_tool_opened",
            crate::telemetry::props([("tool", serde_json::Value::from("duplicates"))]),
            cx,
        );
        let (library, playback) = (views.library.clone(), views.playback.clone());
        let dialog = cx.new(|cx| DuplicatesDialog::new(&library, playback, window, cx));
        self.recount_health_after(&dialog, cx);
        self.show_dialog(dialog, window, cx);
    }

    pub(super) fn open_lossless_check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        crate::telemetry::track(
            &views.library,
            "health_tool_opened",
            crate::telemetry::props([("tool", serde_json::Value::from("lossless_check"))]),
            cx,
        );
        let (library, playback) = (views.library.clone(), views.playback.clone());
        let dialog = cx.new(|cx| LosslessCheckDialog::new(&library, playback, window, cx));
        self.recount_health_after(&dialog, cx);
        self.show_dialog(dialog, window, cx);
    }

    pub(super) fn open_spectrogram(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let library = views.library.clone();
        let Ok(Some(track)) = library.read(cx).store().track(id) else {
            return;
        };
        crate::telemetry::track(
            &library,
            "health_tool_opened",
            crate::telemetry::props([("tool", serde_json::Value::from("spectrogram"))]),
            cx,
        );
        let dialog = cx.new(|cx| SpectrogramDialog::new(&library, track, window, cx));
        self.show_dialog(dialog, window, cx);
    }

    pub(super) fn open_missing_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        crate::telemetry::track(
            &views.library,
            "health_tool_opened",
            crate::telemetry::props([("tool", serde_json::Value::from("missing_files"))]),
            cx,
        );
        let (library, playback) = (views.library.clone(), views.playback.clone());
        let dialog = cx.new(|cx| MissingFilesDialog::new(library, playback, window, cx));
        self.recount_health_after(&dialog, cx);
        self.show_dialog(dialog, window, cx);
    }
}

fn is_newer_version(latest: &str, current: &str) -> bool {
    let parse = |s: &str| -> (u32, u32, u32, bool) {
        let (core, pre) = match s.split_once('-') {
            Some((c, _)) => (c, true),
            None => (s, false),
        };
        let mut parts = core.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
        let major = parts.next().unwrap_or(0);
        let minor = parts.next().unwrap_or(0);
        let patch = parts.next().unwrap_or(0);
        (major, minor, patch, !pre)
    };
    parse(latest) > parse(current)
}
