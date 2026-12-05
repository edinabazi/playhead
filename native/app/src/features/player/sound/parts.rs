//! Small pieces of the Sound panel: section titles, labels, notes, a switch row and the
//! divider between sections.

use gpui_kit::{div, px, Div, FontWeight, IntoElement, ParentElement, Styled};

use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::Switch;

pub fn heading(title: &'static str) -> impl IntoElement {
    div()
        .text_style(TextStyle::BodyMedium)
        .text_color(theme::ink())
        .child(title)
}

/// The name of a control inside a section.
pub fn label(text: &'static str) -> impl IntoElement {
    div()
        .text_style(TextStyle::Footnote)
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::ink())
        .child(text)
}

pub fn note(text: &'static str) -> impl IntoElement {
    div()
        .mt(px(theme::SPACE_1))
        .text_style(TextStyle::Caption)
        .text_color(theme::muted())
        .child(text)
}

/// A section after the first: a hairline, then room on both sides of it.
pub fn section() -> Div {
    div()
        .mt(px(theme::SPACE_7))
        .pt(px(theme::SPACE_7))
        .border_t_1()
        .border_color(theme::hairline())
}

/// A title and a note, with a switch at the end.
pub fn switch_row(title: &'static str, text: &'static str, switch: Switch) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(theme::SPACE_6))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(heading(title))
                .child(note(text)),
        )
        .child(switch)
}
