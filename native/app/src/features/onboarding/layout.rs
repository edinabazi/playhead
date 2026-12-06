//! What every onboarding step is built from, in the app's own language. Every step is one
//! column centred in the window: a title with a line under it, the step's body under that at the
//! step's width, and the whole of it in the middle of the space above the foot, scrolling only
//! when it doesn't fit.

use gpui_kit::{div, prelude::*, px, AnyElement, Div, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled};

use super::motion::{rise, Clock};
use super::footer;
use crate::features::settings::rows;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::app_icon::app_icon;
use crate::widgets::tracked::{tracked, Line};

/// The left and right edge of the scrolling area.
pub const SIDE: f32 = 48.0;
pub const TOP: f32 = 56.0;
/// A step's body width: a single column of choices.
pub const COLUMN: f32 = 560.0;
/// A step's body width when it's columns side by side.
pub const WIDE: f32 = 800.0;
/// How far a line under a title runs before it wraps.
const LINE: f32 = 460.0;

/// One step's whole area. Absolute children sit against their parent in GPUI, so the step's
/// parts need a parent that fills the window.
pub fn page() -> Div {
    div().absolute().inset_0()
}

/// The scrolling area between the top of the window and the buttons, with `body` centred in it
/// both ways.
pub fn frame(body: impl IntoElement) -> Div {
    div()
        .absolute()
        .left(px(SIDE))
        .right(px(SIDE))
        .top(px(TOP))
        .bottom(px(footer::INSET + footer::HEIGHT + theme::SPACE_8))
        .child(
            div().id("onboarding-body").size_full().overflow_y_scroll().child(
                div()
                    .min_h_full()
                    .w_full()
                    .py(px(theme::SPACE_6))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(body),
            ),
        )
}

/// A step: its title and line, then its body under it, `width` wide, all centred.
pub fn screen(clock: Clock, heading: &str, line: &str, width: f32, body: impl IntoElement) -> Div {
    frame(
        div()
            .w_full()
            .max_w(px(width))
            .flex()
            .flex_col()
            .items_center()
            .child(header(clock, heading, line))
            .child(rise(clock, 0.1, div().w_full().mt(px(theme::SPACE_9 + theme::SPACE_3)).child(body)).w_full()),
    )
}

/// A step's title with its line under it, centred.
fn header(clock: Clock, heading: &str, line: &str) -> Div {
    rise(
        clock,
        0.0,
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .child(div().w_full().child(title(heading, 30.0, 36.0, theme::ink())))
            .child(
                div()
                    .mt(px(theme::SPACE_3))
                    .max_w(px(LINE))
                    .text_center()
                    .text_size(px(TextStyle::Callout.size()))
                    .line_height(px(23.0))
                    .text_color(theme::muted())
                    .child(SharedString::from(line.to_string())),
            ),
    )
}

/// The welcomes' header, bigger: the app's icon, a display title, and its line, all centred,
/// with an optional quiet line under them like the player's format line.
pub fn hero(clock: Clock, heading: &str, line: &str, meta: Option<SharedString>) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .child(rise(clock, 0.0, app_icon(72.0)))
        .child(rise(clock, 0.08, div().w_full().mt(px(theme::SPACE_9)).child(title(heading, 44.0, 50.0, theme::ink()))))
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
        .children(meta.map(|meta| {
            rise(clock, 0.18, div().mt(px(theme::SPACE_6)).text_style(TextStyle::Footnote).text_color(theme::muted()).child(meta))
        }))
}

/// A centred title at `size`, tracked tighter the bigger it is, since GPUI draws text without any.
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
            centred: true,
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

/// The quiet label, centred over something centred.
pub fn label_centred(text: &'static str) -> Div {
    label(text).justify_center()
}


/// One settings row: what it is, a line about it, and its control.
pub fn row(title: &str, line: &str, control: impl IntoElement) -> AnyElement {
    rows::row(rows::text(title.to_string(), line.to_string()), Some(control.into_any_element()))
        .px_0()
        .into_any_element()
}
