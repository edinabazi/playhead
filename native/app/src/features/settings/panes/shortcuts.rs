//! Shortcuts: how far the arrow keys move, then every key with its action under Playing,
//! Tracks and Waveform.

use gpui_kit::{div, px, AnyElement, Context, IntoElement, ParentElement, Styled};
use playhead_model::settings::{shortcut_sections, ShortcutRow, SEEK_STEPS, VOLUME_STEPS};

use super::choose;
use crate::features::settings::dialog::SettingsDialog;
use crate::features::settings::rows::{index_of, row, section, segmented, text, Item, Section};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::chip::keycap;

const STEP_WIDTH: f32 = 52.0;

/// A shortcut's keys: each alternative ("⌘ K") as its keycaps, with "or" between them.
fn keys(entries: &[String]) -> AnyElement {
    let mut keys = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(theme::SPACE_2));
    for (index, entry) in entries.iter().enumerate() {
        if index > 0 {
            keys = keys.child(
                div()
                    .px(px(theme::SPACE_1))
                    .text_style(TextStyle::Caption)
                    .text_color(theme::muted())
                    .child("or"),
            );
        }
        for key in entry.split_whitespace() {
            keys = keys.child(keycap(key.to_string()));
        }
    }
    keys.into_any_element()
}

fn shortcut(shortcut: ShortcutRow) -> Item {
    let detail = shortcut.detail.clone().unwrap_or_default();
    let element = row(
        text(shortcut.action, detail.clone()),
        Some(keys(&shortcut.keys)),
    );
    Item::new(shortcut.action, &detail, element).also("shortcut key")
}

pub fn sections(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Vec<Section> {
    let playback = this.saved(cx).playback.clone();
    let steps = vec![
        segmented(
            "seek-step",
            "Seek step",
            "Left and right arrows",
            SEEK_STEPS.map(|(label, _)| label),
            index_of(&SEEK_STEPS, playback.seek_step_seconds),
            STEP_WIDTH,
            choose(cx, SEEK_STEPS.map(|(_, v)| v).to_vec(), |s, v| {
                s.playback.seek_step_seconds = v
            }),
        )
        .also("skip jump arrow"),
        segmented(
            "volume-step",
            "Volume step",
            "Up and down arrows",
            VOLUME_STEPS.map(|(label, _)| label),
            index_of(&VOLUME_STEPS, playback.volume_step_percent),
            STEP_WIDTH,
            choose(cx, VOLUME_STEPS.map(|(_, v)| v).to_vec(), |s, v| {
                s.playback.volume_step_percent = v
            }),
        )
        .also("arrow loudness"),
    ];
    let mut sections = vec![section("Steps", steps)];
    sections.extend(
        shortcut_sections(&playback, "⌘")
            .into_iter()
            .map(|(title, rows)| section(title, rows.into_iter().map(shortcut).collect())),
    );
    sections
}
