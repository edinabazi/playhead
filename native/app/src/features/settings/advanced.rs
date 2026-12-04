//! The Advanced pane (`AdvancedSettingsPane.tsx`): maintenance actions, rescan on launch and
//! anonymous usage.

use gpui_kit::{div, prelude::*, AnyElement, App, Context, IntoElement, ParentElement, Window};
use playhead_model::settings::{footer_status, AdvancedAction};

use super::controls::{action_card, footer, pane_body, switch_card};
use super::dialog::SettingsDialog;
use crate::widgets::icon::Icon;

fn action_icon(action: AdvancedAction) -> Icon {
    match action {
        AdvancedAction::OpenDataFolder | AdvancedAction::ExportLibraryBackup => Icon::FolderOpen,
        AdvancedAction::ClearWaveformCache => Icon::AudioWaveform,
        AdvancedAction::RebuildLibraryIndex => Icon::RotateCcw,
        AdvancedAction::ResetAppState => Icon::Trash,
        AdvancedAction::ImportLibraryBackup => Icon::FolderPlus,
    }
}

pub fn pane(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let saved = this.saved(cx);
    let changed = this.draft.library_changed(saved) || this.draft.telemetry_changed(saved);
    let mut cards: Vec<AnyElement> = AdvancedAction::ALL
        .into_iter()
        .map(|action| {
            let run = this.hooks.advanced.clone();
            action_card(
                gpui_kit::SharedString::from(action.title()),
                Some(action_icon(action)),
                action.title(),
                action.description(),
                Box::new(move |_, window, cx| run(action, window, cx)),
            )
            .into_any_element()
        })
        .collect();
    let entity = cx.entity();
    cards.push(
        switch_card(
            "rescan-on-launch",
            "Rescan on launch",
            "Refresh watched folders each time Playhead opens.",
            this.draft.library.rescan_on_launch,
            move |checked: &bool, _: &mut Window, cx: &mut App| {
                let checked = *checked;
                entity.update(cx, |this, cx| {
                    this.edit(cx, |draft| draft.library.rescan_on_launch = checked)
                });
            },
        )
        .into_any_element(),
    );
    let entity = cx.entity();
    cards.push(
        switch_card(
            "telemetry",
            "Share anonymous usage",
            "Send anonymous product events like app opens and feature use. Turn this off at any \
             time. Playhead never sends file paths, track names, artists, albums, artwork, or \
             library contents.",
            this.draft.telemetry.enabled,
            move |checked: &bool, _: &mut Window, cx: &mut App| {
                let checked = *checked;
                entity.update(cx, |this, cx| {
                    this.edit(cx, |draft| draft.telemetry.enabled = checked)
                });
            },
        )
        .into_any_element(),
    );
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(pane_body("advanced-pane", cards, true))
        .child(footer(
            footer_status("Advanced", changed),
            changed,
            Box::new(cx.listener(|this, _, _, cx| {
                let saved = this.saved(cx).clone();
                this.edit(cx, |draft| {
                    draft.reset_library(&saved);
                    draft.reset_telemetry(&saved);
                });
            })),
            Box::new(cx.listener(|this, _, window, cx| {
                this.save(
                    |draft, settings| {
                        draft.apply_library(settings);
                        draft.apply_telemetry(settings);
                    },
                    window,
                    cx,
                )
            })),
        ))
        .into_any_element()
}
