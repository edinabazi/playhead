//! Data: backups, caches and starting over, the one that throws everything away last and in
//! the danger word.

use gpui_kit::{Context, SharedString};
use playhead_model::settings::AdvancedAction;

use crate::features::settings::dialog::SettingsDialog;
use crate::features::settings::rows::{button, section, Item, Section};
use crate::widgets::ButtonVariant;

fn action(this: &SettingsDialog, action: AdvancedAction) -> Item {
    let run = this.hooks.advanced.clone();
    button(
        SharedString::from(action.title()),
        action.title(),
        action.description(),
        action.verb(),
        if action.is_destructive() {
            ButtonVariant::Danger
        } else {
            ButtonVariant::Secondary
        },
        Box::new(move |_, window, cx| run(action, window, cx)),
    )
}

pub fn sections(this: &SettingsDialog, _: &mut Context<SettingsDialog>) -> Vec<Section> {
    use AdvancedAction::*;
    vec![
        section(
            "Backups",
            vec![
                action(this, ExportLibraryBackup).also("export save"),
                action(this, ImportLibraryBackup).also("import restore"),
            ],
        ),
        section(
            "Maintenance",
            vec![
                action(this, OpenDataFolder).also("finder files location"),
                action(this, ClearWaveformCache).also("cache"),
                action(this, RebuildLibraryIndex).also("database reindex"),
            ],
        ),
        section(
            "Start over",
            vec![action(this, ResetAppState).also("reset wipe erase")],
        ),
    ]
}
