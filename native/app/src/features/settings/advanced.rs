//! The Advanced pane: General (rescan on launch, anonymous usage) and Data (maintenance
//! actions, the one that throws something away last and in the danger word).

use gpui_kit::{AnyElement, App, Context, IntoElement, SharedString, Window};
use playhead_model::settings::{footer_status, AdvancedAction};

use super::dialog::SettingsDialog;
use super::panes::pane;
use super::rows::{body, button_row, footer, section, switch_row};
use crate::widgets::ButtonVariant;

pub fn pane_view(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let saved = this.saved(cx);
    let changed = this.draft.library_changed(saved) || this.draft.telemetry_changed(saved);
    let entity = cx.entity();
    let rescan = switch_row(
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
    );
    let entity = cx.entity();
    let telemetry = switch_row(
        "telemetry",
        "Share anonymous usage",
        "App opens and feature use only. Never file paths, track names, artists, artwork or \
         anything in your library.",
        this.draft.telemetry.enabled,
        move |checked: &bool, _: &mut Window, cx: &mut App| {
            let checked = *checked;
            entity.update(cx, |this, cx| {
                this.edit(cx, |draft| draft.telemetry.enabled = checked)
            });
        },
    );
    let data = AdvancedAction::LISTED
        .into_iter()
        .map(|action| {
            let run = this.hooks.advanced.clone();
            button_row(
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
        })
        .collect();
    let sections = vec![
        section("General", vec![rescan, telemetry]).into_any_element(),
        section("Data", data).into_any_element(),
    ];
    pane(
        body("advanced-pane", sections),
        footer(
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
        ),
    )
}
