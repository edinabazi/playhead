//! What every onboarding step is built from, in the app's own language: a header like the
//! player's (an art tile, the title, a line under it and a meta line), the big version of it
//! for the two welcomes, and groups of settings rows under a quiet label like the sidebar's.

use gpui_kit::{div, prelude::*, px, AnyElement, Div, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled};

use super::motion::{rise, Clock};
use super::{mark, nav, strip};
use crate::features::settings::rows;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};
use crate::widgets::tracked::{tracked, Line};

/// The left and right edge of everything, the strip's included.
pub const SIDE: f32 = strip::SIDE;
pub const TOP: f32 = 64.0;
/// The widest a column of rows gets.
pub const COLUMN: f32 = 640.0;

/// One step's whole area. Absolute children sit against their parent in GPUI, so the step's
/// parts need a parent that fills the window.
pub fn page() -> Div {
    div().absolute().inset_0()
}

/// The scrolling area between the top of the window and the buttons.
pub fn frame(body: impl IntoElement) -> Div {
    div()
        .absolute()
        .left(px(SIDE))
        .right(px(SIDE))
        .top(px(TOP))
        .bottom(px(strip::HEIGHT + nav::HEIGHT + theme::SPACE_9 * 2.0))
        .child(div().id("onboarding-body").size_full().overflow_y_scroll().child(body))
}

/// A step: its header, then its body under it.
pub fn screen(clock: Clock, header: Div, body: impl IntoElement) -> Div {
    frame(div().child(header).child(rise(clock, 0.1, div().mt(px(theme::SPACE_9)).child(body))))
}

/// The player's header for a step: a tile with the step's icon, its title, and a line under it.
pub fn header(clock: Clock, glyph: Icon, heading: &str, line: Option<SharedString>) -> Div {
    rise(
        clock,
        0.0,
        div()
            .flex()
            .items_center()
            .gap(px(theme::ART_TEXT_GAP))
            .child(
                div()
                    .flex_none()
                    .size(px(theme::ART_PLAYER))
                    .rounded(px(theme::RADIUS_MD))
                    .bg(theme::wash())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(glyph, 24.0, theme::ink())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(theme::SPACE_1))
                    .child(title(heading, 26.0, 32.0, theme::ink()))
                    .children(line.map(|line| div().text_style(TextStyle::Body).text_color(theme::muted()).child(line))),
            ),
    )
}

/// The welcomes' header: the app's mark on a big tile, a display title, its line, and a meta
/// line like the player's format line.
pub fn hero(clock: Clock, heading: &str, line: &str, meta: SharedString) -> Div {
    div()
        .child(rise(
            clock,
            0.0,
            div()
                .size(px(120.0))
                .rounded(px(24.0))
                .bg(theme::wash())
                .flex()
                .items_center()
                .justify_center()
                .child(mark::still(68.0)),
        ))
        .child(rise(clock, 0.08, title(heading, 44.0, 50.0, theme::ink())).mt(px(theme::SPACE_9)))
        .child(rise(
            clock,
            0.13,
            div()
                .mt(px(theme::SPACE_3))
                .text_size(px(19.0))
                .line_height(px(26.0))
                .text_color(theme::muted())
                .child(SharedString::from(line.to_string())),
        ))
        .child(rise(clock, 0.18, div().mt(px(theme::SPACE_6)).text_style(TextStyle::Footnote).text_color(theme::muted()).child(meta)))
}

/// A title at `size`, tracked tighter the bigger it is, since GPUI draws text without any.
pub fn title(text: &str, size: f32, line_height: f32, color: Hsla) -> Div {
    let tracking_em = if cfg!(target_os = "macos") { -0.012 } else { -0.018 } - size * 0.0003;
    tracked(
        SharedString::from(text.to_string()),
        Line {
            family: theme::sans_family(),
            size,
            line_height,
            weight: FontWeight::SEMIBOLD,
            color,
            tracking_em,
        },
    )
}

/// The quiet label over a group, like the sidebar's.
pub fn label(text: &'static str) -> Div {
    div()
        .h(px(theme::ROW_HEAD))
        .flex()
        .items_center()
        .text_style(TextStyle::Footnote)
        .text_color(theme::muted())
        .child(text)
}

/// A group of settings rows under its label.
pub fn group(heading: &'static str, rows: Vec<AnyElement>) -> Div {
    div().flex().flex_col().child(label(heading)).children(rows)
}

/// One settings row: what it is, a line about it, and its control.
pub fn row(title: &str, line: &str, control: impl IntoElement) -> AnyElement {
    rows::row(rows::text(title.to_string(), line.to_string()), Some(control.into_any_element()))
        .px_0()
        .into_any_element()
}
