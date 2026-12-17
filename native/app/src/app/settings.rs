//! Opening the Settings dialog and running what it asks for: the transparency preview, folder
//! actions and the Advanced pane's maintenance actions.

use std::rc::Rc;

use gpui_kit::{App, AppContext, Context, Entity, Window};
use playhead_model::actions::Tone;
use playhead_model::settings::{AdvancedAction, SessionSettings};

use super::PlayheadApp;
use crate::features::dialogs::{ConfirmDialog, ListenBrainzDialog, NetworkSourceDialog};
use crate::features::settings::{SettingsDialog, SettingsHooks, SettingsStores};
use crate::stores::ToastStore;

fn toast(toasts: &Entity<ToastStore>, text: impl Into<String>, tone: Tone, cx: &mut App) {
    toasts.update(cx, |toasts, cx| toasts.message(text, tone, cx));
}

impl PlayheadApp {
    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // ⌘, while Settings is already up leaves the one that is open.
        if self.dialog_open::<SettingsDialog>() {
            return;
        }
        let Ok(views) = &self.views else { return };
        crate::telemetry::track(&views.library, "settings_opened", Default::default(), cx);
        let stores = SettingsStores {
            library: views.library.clone(),
            integrations: views.integrations.clone(),
            updater: views.updater.clone(),
            playback: views.playback.clone(),
            health: views.health.clone(),
            analysis: views.analysis.clone(),
        };
        let app = cx.entity().downgrade();
        let hooks = SettingsHooks {
            preview_transparency: Rc::new({
                let app = app.clone();
                move |value, _, cx| {
                    app.update(cx, |this, cx| {
                        this.transparency_preview = value;
                        cx.notify();
                    })
                    .ok();
                }
            }),
            add_folder: Rc::new({
                let app = app.clone();
                move |window, cx| {
                    app.update(cx, |this, cx| this.add_folder(window, cx)).ok();
                }
            }),
            rescan: Rc::new({
                let app = app.clone();
                move |window, cx| {
                    app.update(cx, |this, cx| this.rescan_library(window, cx))
                        .ok();
                }
            }),
            remove_folder: Rc::new({
                let app = app.clone();
                move |folder_id, window, cx| {
                    app.update(cx, |this, cx| {
                        this.remove_folder_dialog(&folder_id, window, cx)
                    })
                    .ok();
                }
            }),
            connect_listenbrainz: Rc::new({
                let app = app.clone();
                move |window, cx| {
                    app.update(cx, |this, cx| {
                        let Ok(views) = &this.views else { return };
                        let store = views.integrations.clone();
                        let dialog = cx.new(|cx| ListenBrainzDialog::new(store, window, cx));
                        this.show_dialog(dialog, window, cx);
                    })
                    .ok();
                }
            }),
            add_network_source: Rc::new({
                let app = app.clone();
                move |window, cx| {
                    app.update(cx, |this, cx| this.open_network_source_dialog(window, cx))
                        .ok();
                }
            }),
            sync_network_source: Rc::new({
                let app = app.clone();
                move |server_id, _, cx| {
                    app.update(cx, |this, cx| this.sync_network_source(&server_id, cx))
                        .ok();
                }
            }),
            remove_network_source: Rc::new({
                let app = app.clone();
                move |server_id, _, cx| {
                    app.update(cx, |this, cx| this.remove_network_source(&server_id, cx))
                        .ok();
                }
            }),
            advanced: Rc::new({
                let app = app.clone();
                move |action, window, cx| {
                    app.update(cx, |this, cx| this.advanced_action(action, window, cx))
                        .ok();
                }
            }),
            care: Rc::new({
                let app = app.clone();
                move |tool, window, cx| {
                    app.update(cx, |this, cx| this.open_care_tool(tool, window, cx))
                        .ok();
                }
            }),
            import_djay: Rc::new(move |path, _, cx| {
                app.update(cx, |this, cx| this.import_djay_library(path, cx))
                    .ok();
            }),
        };
        let dialog = cx.new(|cx| SettingsDialog::new(stores, hooks, window, cx));
        self.show_dialog(dialog, window, cx);
    }

    /// Runs an Advanced action, asking first when it cannot be undone.
    fn advanced_action(
        &mut self,
        action: AdvancedAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(confirmation) = action.confirmation() else {
            self.run_advanced(action, window, cx);
            return;
        };
        let mut description = confirmation.description.to_string();
        if action == AdvancedAction::RemoveAllCuePoints {
            let Ok(views) = &self.views else { return };
            let markers = &views.library.read(cx).shell().track_markers;
            let count = markers.values().filter(|points| !points.is_empty()).count();
            if count == 0 {
                toast(&views.toasts, "No cue points to remove.", Tone::Info, cx);
                return;
            }
            let tracks = playhead_model::format::count(count as u64, "track", "tracks");
            description = format!("This affects {tracks}. {description}");
        }
        let app = cx.entity().downgrade();
        let accept = Rc::new(move |_: (), window: &mut Window, cx: &mut App| {
            app.update(cx, |this, cx| this.run_advanced(action, window, cx))
                .ok();
        });
        let dialog = cx.new(|cx| {
            ConfirmDialog::new(
                confirmation.title,
                description,
                confirmation.action_label,
                accept,
                window,
                cx,
            )
        });
        self.show_dialog(dialog, window, cx);
    }

    fn run_advanced(
        &mut self,
        action: AdvancedAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        let toasts = views.toasts.clone();
        match action {
            AdvancedAction::OpenDataFolder => {
                cx.open_with_system(&self.paths.root);
                toast(&toasts, "Data folder opened.", Tone::Success, cx);
            }
            AdvancedAction::ClearWaveformCache => {
                match playhead_core::cache::clear_waveforms(&self.paths.waveforms()) {
                    Ok(()) => toast(&toasts, "Waveform cache cleared.", Tone::Success, cx),
                    Err(error) => toast(
                        &toasts,
                        format!("Could not clear the waveform cache: {error}"),
                        Tone::Error,
                        cx,
                    ),
                }
            }
            AdvancedAction::ResetAppState => {
                let (library, playback) = (views.library.clone(), views.playback.clone());
                playback.update(cx, |playback, cx| {
                    let current: Vec<String> = playback.status().track_id.iter().cloned().collect();
                    playback.forget(&current, cx);
                });
                library.update(cx, |library, cx| {
                    library.update_session(cx, |shell| {
                        shell.settings.session = SessionSettings::default();
                    })
                });
                toast(&toasts, "App state reset.", Tone::Success, cx);
            }
            AdvancedAction::RebuildLibraryIndex => self.rescan_library(window, cx),
            AdvancedAction::ExportLibraryBackup => self.export_backup(window, cx),
            AdvancedAction::ImportLibraryBackup => self.import_backup(window, cx),
            AdvancedAction::RemoveAllCuePoints => {
                views.library.update(cx, |library, cx| {
                    library.update(cx, playhead_model::actions::remove_all_cue_points)
                });
            }
            AdvancedAction::ClearPlayHistory => {
                views
                    .library
                    .update(cx, |library, cx| library.clear_play_history(cx));
                toast(&toasts, "Listening history cleared.", Tone::Success, cx);
            }
        }
    }

    fn open_network_source_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity().downgrade();
        let on_accept = Rc::new(
            move |server: playhead_model::network::NetworkServer, _: &mut Window, cx: &mut App| {
                app.update(cx, |this, cx| {
                    let Ok(views) = &this.views else { return };
                    let kind = match server.kind {
                        playhead_model::network::NetworkServerKind::Subsonic => "subsonic",
                        playhead_model::network::NetworkServerKind::Jellyfin => "jellyfin",
                        playhead_model::network::NetworkServerKind::WebDav => "webdav",
                        playhead_model::network::NetworkServerKind::Smb => "smb",
                        playhead_model::network::NetworkServerKind::DirectUrl => "direct_url",
                    };
                    crate::telemetry::track(
                        &views.library,
                        "network_source_added",
                        crate::telemetry::props([("kind", serde_json::Value::from(kind))]),
                        cx,
                    );
                    let id = server.id.clone();
                    views
                        .library
                        .update(cx, |lib, cx| lib.add_network_server(server, cx));
                    this.sync_network_source(&id, cx);
                })
                .ok();
            },
        );
        let dialog = cx.new(|cx| NetworkSourceDialog::new(on_accept, window, cx));
        self.show_dialog(dialog, window, cx);
    }

    fn sync_network_source(&mut self, server_id: &str, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        let library = views.library.clone();
        let toasts = views.toasts.clone();
        let (server, extensions, artwork_dir) = {
            let lib = library.read(cx);
            let Some(server) = lib
                .network_servers()
                .iter()
                .find(|s| s.id == server_id)
                .cloned()
            else {
                return;
            };
            let extensions = lib
                .shell()
                .settings
                .library
                .enabled_audio_extensions
                .clone();
            (server, extensions, lib.paths().artwork())
        };
        let name = server.name.clone();
        toast(&toasts, format!("Syncing {name}…"), Tone::Info, cx);
        let task = cx.background_executor().spawn(async move {
            playhead_model::network::sync_server(&server, &extensions, &artwork_dir)
        });
        cx.spawn(async move |_, cx| {
            let result = task.await;
            cx.update(|cx| match result {
                Ok(scanned) => {
                    let count = scanned.tracks.len();
                    library.update(cx, |lib, cx| {
                        lib.apply_scan(scanned, &Default::default(), true, cx)
                    });
                    toast(
                        &toasts,
                        format!("Synced {name} ({count} tracks)."),
                        Tone::Success,
                        cx,
                    );
                }
                Err(error) => {
                    toast(
                        &toasts,
                        format!("Could not sync {name}: {error}"),
                        Tone::Error,
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    fn remove_network_source(&mut self, server_id: &str, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        let removed = views
            .library
            .update(cx, |lib, cx| lib.remove_network_server(server_id, cx));
        if !removed.is_empty() {
            views
                .playback
                .update(cx, |playback, cx| playback.forget(&removed, cx));
        }
        toast(&views.toasts, "Network source removed.", Tone::Info, cx);
    }
}
