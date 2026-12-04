//! Small pieces of the Sound panel: preset pills, segmented options, headings and notes.

use gpui_kit::{div, prelude::*, px, FontWeight, IntoElement, ParentElement, Styled};

use crate::theme;

pub fn pill(
    id: (&'static str, usize),
    label: &str,
    active: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .h(px(28.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .rounded_full()
        .border_1()
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when(active, |pill| {
            pill.border_color(theme::primary_alpha(0.45))
                .bg(theme::primary_alpha(0.15))
                .text_color(theme::foreground())
        })
        .when(!active, |pill| {
            pill.border_color(theme::white(0.1))
                .bg(theme::white(0.035))
                .text_color(theme::text_secondary())
                .hover(|pill| pill.bg(theme::white(0.07)).text_color(theme::foreground()))
        })
        .child(label.to_string())
}

pub fn segment(
    id: (&'static str, usize),
    label: String,
    active: bool,
    height: f32,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .h(px(height))
        .px(px(10.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when(active, |segment| {
            segment
                .bg(theme::primary())
                .text_color(theme::primary_foreground())
        })
        .when(!active, |segment| {
            segment
                .text_color(theme::text_secondary())
                .hover(|s| s.text_color(theme::foreground()))
        })
        .child(label)
}

pub fn heading(title: &'static str, size: f32) -> impl IntoElement {
    div()
        .text_size(px(size))
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(px(20.0))
        .child(title)
}

pub fn note(text: &'static str) -> impl IntoElement {
    div()
        .mt(px(2.0))
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .line_height(px(16.0))
        .text_color(theme::text_secondary())
        .child(text)
}
