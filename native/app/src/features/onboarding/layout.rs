//! What every onboarding step is built from, in the app's own language. Every step is one
//! column centred in the window: a header stacked in the middle (an icon tile, the title, a line
//! under it), its body under that at the step's width, and the whole of it in the middle of the
//! space above the buttons, scrolling only when it doesn't fit.

use gpui_kit::{div, prelude::*, px, AnyElement, Div, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled};

use super::motion::{rise, Clock};
use super::{nav, strip};
use crate::features::settings::rows;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::app_icon::app_icon;
use crate::widgets::icon::{icon, Icon};
use crate::widgets::tracked::{tracked, Line};

/// The left and right edge of everything, the strip's included.
pub const SIDE: f32 = strip::SIDE;
pub const TOP: f32 = 56.0;
/// A step's body width: a single column of choices.
pub const COLUMN: f32 = 640.0;
/// A step's body width when it's two columns of settings side by side.
pub const WIDE: f32 = 880.0;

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
        .bottom(px(strip::HEIGHT + nav::HEIGHT + theme::SPACE_9 + theme::SPACE_6))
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

/// A step: its header, then its body under it, `width` wide, all centred.
pub fn screen(clock: Clock, header: Div, width: f32, body: impl IntoElement) -> Div {
    screen_spaced(clock, header, width, theme::SPACE_9 + theme::SPACE_4, body)
}

/// A step whose body sits `gap` under its header, for a step with more to fit than most.
pub fn screen_spaced(clock: Clock, header: Div, width: f32, gap: f32, body: impl IntoElement) -> Div {
    frame(
        div()
            .w_full()
            .max_w(px(width))
            .flex()
            .flex_col()
            .items_center()
            .child(header)
            .child(rise(clock, 0.1, div().w_full().mt(px(gap)).child(body)).w_full()),
    )
}

/// A step's header, stacked in the middle: a tile with the step's icon, its title, and a line.
pub fn header(clock: Clock, glyph: Icon, heading: &str, line: Option<SharedString>) -> Div {
    stacked(clock, Some(glyph), heading, line)
}

/// The header without its tile, for a step that needs the room.
pub fn header_bare(clock: Clock, heading: &str, line: Option<SharedString>) -> Div {
    stacked(clock, None, heading, line)
}

fn stacked(clock: Clock, glyph: Option<Icon>, heading: &str, line: Option<SharedString>) -> Div {
    rise(
        clock,
        0.0,
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .children(glyph.map(|glyph| {
                div()
                    .flex_none()
                    .mb(px(theme::SPACE_7))
                    .size(px(theme::ART_PLAYER))
                    .rounded(px(theme::RADIUS_MD + 2.0))
                    .bg(theme::wash())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(glyph, 24.0, theme::ink()))
            }))
            .child(div().w_full().child(title(heading, 30.0, 36.0, theme::ink())))
            .children(line.map(|line| {
                div().mt(px(theme::SPACE_2)).text_style(TextStyle::Callout).text_color(theme::muted()).child(line)
            })),
    )
}

/// The welcomes' header, bigger: the app's icon, a display title, its line, and a meta line
/// like the player's format line, all centred.
pub fn hero(clock: Clock, heading: &str, line: &str, meta: SharedString) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .child(rise(clock, 0.0, app_icon(80.0)))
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
        .child(rise(clock, 0.18, div().mt(px(theme::SPACE_6)).text_style(TextStyle::Footnote).text_color(theme::muted()).child(meta)))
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
