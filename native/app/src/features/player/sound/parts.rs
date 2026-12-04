//! Small pieces of the Sound panel: section titles, notes and the divider between sections.

use gpui_kit::{div, px, Div, IntoElement, ParentElement, Styled};

use crate::theme::{self, TextStyle, TypeStyled};

pub fn heading(title: &'static str) -> impl IntoElement {
    div()
        .text_style(TextStyle::BodyMedium)
        .text_color(theme::ink())
        .child(title)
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
