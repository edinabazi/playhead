//! The Shortcuts pane: every key with its action, under Playing, Tracks and Waveform, with the
//! saved seek and volume steps in the details. Nothing to save, so no footer.

use gpui_kit::{div, px, AnyElement, Context, IntoElement, ParentElement, Styled};
use playhead_model::settings::{shortcut_sections, ShortcutRow};

use super::dialog::SettingsDialog;
use super::rows::{body, row, section, text};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::chip::keycap;

/// A shortcut's keys: each alternative ("⌘ K") as its keycaps, with "or" between them.
fn keys(entries: Vec<String>) -> AnyElement {
    let mut keys = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(theme::SPACE_2));
    for (index, entry) in entries.into_iter().enumerate() {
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

fn shortcut(row_data: ShortcutRow) -> AnyElement {
    let detail = row_data.detail.unwrap_or_default();
    row(text(row_data.action, detail), Some(keys(row_data.keys))).into_any_element()
}

pub fn pane(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let sections = shortcut_sections(&this.saved(cx).playback, "⌘")
        .into_iter()
        .map(|(title, rows)| {
            section(title, rows.into_iter().map(shortcut).collect()).into_any_element()
        })
        .collect();
    body("shortcuts-pane", sections)
}
