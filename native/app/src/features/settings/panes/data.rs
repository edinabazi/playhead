//! Data: backups, caches and starting over, the one that throws everything away last and in
//! the danger word.

use gpui_kit::{Context, SharedString};
use playhead_model::settings::{AdvancedAction, PlayCounts};

use super::{choose, position, toggle};
use crate::features::settings::dialog::SettingsDialog;
use crate::features::settings::rows::{button, section, segmented, switch, Item, Section};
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

const COUNTS_WIDTH: f32 = 104.0;

/// Listening history: whether plays are kept, when one counts, and clearing them.
fn history(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Section {
    let history = this.saved(cx).history.clone();
    let mut items = vec![switch(
        "keep-history",
        "Keep listening history",
        "Recently Played and your listening summary",
        history.enabled,
        toggle(cx, |s, on| s.history.enabled = on),
    )
    .also("recently played plays stats")];
    if history.enabled {
        let rules = PlayCounts::ALL.to_vec();
        items.push(
            segmented(
                "play-counts",
                "A play counts after",
                "How much of a track you hear before it's a play",
                PlayCounts::ALL.map(PlayCounts::label),
                position(&rules, &history.counts),
                COUNTS_WIDTH,
                choose(cx, rules.clone(), |s, rule| s.history.counts = rule),
            )
            .also("play count threshold"),
        );
    }
    items.push(action(this, AdvancedAction::ClearPlayHistory).also("delete forget"));
    section("History", items)
}

pub fn sections(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Vec<Section> {
    use AdvancedAction::*;
    vec![
        history(this, cx),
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
                action(this, RemoveAllCuePoints).also("clear delete hot cues markers"),
            ],
        ),
        section(
            "Start over",
            vec![action(this, ResetAppState).also("reset wipe erase")],
        ),
    ]
}
