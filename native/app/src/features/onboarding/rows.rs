//! A row like the track list's: a 40 px art tile, a title with a line under it, and whatever
//! sits at its end. The ready step's accounts.

use gpui_kit::{div, prelude::*, px, AnyElement, Div, IntoElement, ParentElement, SharedString, Stateful, Styled};

use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};
use crate::window::no_drag;

pub struct Row {
    pub id: SharedString,
    pub art: AnyElement,
    pub title: SharedString,
    pub line: Option<SharedString>,
    pub end: Option<AnyElement>,
}

/// The tile with `glyph` on it, as a row's art.
pub fn tile(glyph: Icon, on: bool) -> AnyElement {
    tile_with(icon(glyph, 18.0, if on { theme::ink() } else { theme::muted() }))
}

/// The tile with anything on it.
pub fn tile_with(inner: impl IntoElement) -> AnyElement {
    div()
        .flex_none()
        .size(px(theme::ART_ROW))
        .rounded(px(theme::RADIUS_SM))
        .bg(theme::wash())
        .flex()
        .items_center()
        .justify_center()
        .child(inner)
        .into_any_element()
}

pub fn row(row: Row) -> Stateful<Div> {
    no_drag(div())
        .id(row.id)
        .h(px(theme::ROW_TRACK))
        .px(px(theme::ROW_INSET))
        .rounded(px(theme::RADIUS_SM))
        .flex()
        .items_center()
        .gap(px(theme::SPACE_5))
        .hover(|row| row.bg(theme::hover_tint()))
        .child(row.art)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_style(TextStyle::Body)
                        .truncate()
                        .child(row.title),
                )
                .children(row.line.map(|line| {
                    div().text_style(TextStyle::Footnote).text_color(theme::muted()).truncate().child(line)
                })),
        )
        .children(row.end)
}
