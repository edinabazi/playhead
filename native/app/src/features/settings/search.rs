//! Search across every pane: the rows whose words hold every searched word, grouped under
//! "Pane · Section", live controls and all.

use gpui_kit::{div, px, AnyElement, Context, IntoElement, ParentElement, Styled, Window};
use playhead_model::settings::SettingsCategory;

use super::dialog::SettingsDialog;
use super::panes;
use super::rows::{self, section, Section};
use crate::theme::{self, TextStyle, TypeStyled};

pub fn results(
    this: &mut SettingsDialog,
    words: &[String],
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let mut found: Vec<Section> = Vec::new();
    for category in SettingsCategory::ALL {
        for pane_section in panes::sections(this, category, window, cx) {
            let context = format!("{} {}", category.label(), pane_section.title).to_lowercase();
            let items: Vec<_> = pane_section
                .items
                .into_iter()
                .filter(|item| item.matches(words, &context))
                .collect();
            if !items.is_empty() {
                found.push(section(
                    format!("{} · {}", category.label(), pane_section.title),
                    items,
                ));
            }
        }
    }
    if found.is_empty() {
        let query = this.query.read(cx).value().trim().to_string();
        return div()
            .flex()
            .flex_1()
            .justify_center()
            .pt(px(theme::SPACE_9))
            .text_style(TextStyle::Body)
            .text_color(theme::muted())
            .child(format!("No settings match \u{201c}{query}\u{201d}."))
            .into_any_element();
    }
    rows::body("settings-search", rows::render(found, false))
}
