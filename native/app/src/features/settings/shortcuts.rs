//! The Shortcuts pane (`ShortcutsSettingsPane.tsx`): every key with its action, from the saved
//! playback steps.

use gpui_kit::{
    div, prelude::*, px, AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled,
};
use playhead_model::settings::shortcuts;

use super::controls::pane_body;
use super::dialog::SettingsDialog;
use crate::theme;

fn key(label: String) -> impl IntoElement {
    div()
        .rounded(px(9.0))
        .border_1()
        .border_color(theme::white(0.1))
        .bg(theme::white(0.1))
        .px(px(8.0))
        .py(px(4.0))
        .font_family(theme::mono_family())
        .text_size(px(11.0))
        .line_height(px(11.0))
        .font_weight(FontWeight::MEDIUM)
        .child(label)
}

pub fn pane(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let rows = shortcuts(&this.saved(cx).playback, "⌘");
    let list = div()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(px(22.0))
        .border_1()
        .border_color(theme::white(0.1))
        .bg(theme::white(0.035))
        .children(rows.into_iter().enumerate().map(|(index, row)| {
            div()
                .min_h(px(58.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.0))
                .px(px(16.0))
                .py(px(12.0))
                .when(index > 0, |line| {
                    line.border_t_1().border_color(theme::white(0.1))
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(13.0))
                                .line_height(px(20.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(row.action),
                        )
                        .children(row.detail.map(|detail| {
                            div()
                                .text_size(px(12.0))
                                .line_height(px(16.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme::text_secondary())
                                .child(detail)
                        })),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(6.0))
                        .children(row.keys.into_iter().map(key)),
                )
        }));
    pane_body("shortcuts-pane", vec![list.into_any_element()], false)
}
