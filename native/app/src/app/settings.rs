//! Opening the Settings dialog and running what it asks for: the transparency preview, folder
//! actions and the Advanced pane's maintenance actions.

use std::rc::Rc;

use gpui_kit::{App, AppContext, Context, Entity, Window};
use playhead_model::actions::Tone;
use playhead_model::settings::{AdvancedAction, SessionSettings};

use super::PlayheadApp;
use crate::features::dialogs::ConfirmDialog;
use crate::features::settings::{SettingsDialog, SettingsHooks};
use crate::stores::ToastStore;

fn toast(toasts: &Entity<ToastStore>, text: impl Into<String>, tone: Tone, cx: &mut App) {
    toasts.update(cx, |toasts, cx| toasts.message(text, tone, cx));
}

impl PlayheadApp {
    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        let library = views.library.clone();
        let toasts = views.toasts.clone();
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
            find_duplicates: Rc::new({
                let app = app.clone();
                move |window, cx| {
                    app.update(cx, |this, cx| this.open_duplicates(window, cx))
                        .ok();
                }
            }),
            toast: Rc::new({
                let toasts = toasts.clone();
                move |(text, tone), _, cx| toast(&toasts, text, tone, cx)
            }),
            advanced: Rc::new(move |action, window, cx| {
                app.update(cx, |this, cx| this.advanced_action(action, window, cx))
                    .ok();
            }),
        };
        let dialog = cx.new(|cx| SettingsDialog::new(library, hooks, window, cx));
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
        let app = cx.entity().downgrade();
        let accept = Rc::new(move |_: (), window: &mut Window, cx: &mut App| {
            app.update(cx, |this, cx| this.run_advanced(action, window, cx))
                .ok();
        });
        let dialog = cx.new(|cx| {
            ConfirmDialog::new(
                confirmation.title,
                confirmation.description,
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
        }
    }
}
