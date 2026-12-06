//! A row like the track list's: its number, a 40 px art tile, a title with a line under it,
//! and whatever sits at its end. The listen step's choices, the folders, the accounts.

use gpui_kit::{div, prelude::*, px, AnyElement, Div, IntoElement, ParentElement, SharedString, Stateful, Styled};

use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};
use crate::window::no_drag;

/// The number column at a row's start: a number, kept empty so a row lines up with numbered
/// ones above it, or left out when nothing in the list is numbered.
pub enum Number {
    Shown(usize),
    Blank,
    Gone,
}

pub struct Row {
    pub id: SharedString,
    pub number: Number,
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
        .when(!matches!(row.number, Number::Gone), |line| {
            line.child(
                div()
                    .flex_none()
                    .w(px(24.0))
                    .text_style(TextStyle::Caption)
                    .text_color(theme::muted())
                    .when_some(match row.number {
                        Number::Shown(n) => Some(SharedString::from(n.to_string())),
                        _ => None,
                    }, |slot, n| slot.child(n)),
            )
        })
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
