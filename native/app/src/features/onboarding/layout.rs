//! What every onboarding screen is built from: a large title with a line under it, the body,
//! the row of buttons above the strip with the yellow one that moves on, the wordmark, and the
//! panels of settings rows the choices sit in.

use gpui_kit::{
    div, prelude::*, px, svg, AnyElement, App, ClickEvent, Div, FontWeight, Hsla, IntoElement,
    ParentElement, SharedString, Styled, Window,
};

use super::motion::{fade, rise, Clock};
use super::strip;
use crate::features::settings::rows;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::button::ButtonSize;
use crate::widgets::icon::{icon_stroke, Icon};
use crate::widgets::tracked::{tracked, Line};
pub use crate::widgets::tracked::Align;
use crate::widgets::{Button, ButtonVariant};
use crate::window::no_drag;

pub const SIDE: f32 = 72.0;
pub const TOP: f32 = 76.0;
const NAV: f32 = 46.0;
const NAV_GAP: f32 = 22.0;

pub type Handler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// One step's whole area. Absolute children sit against their parent in GPUI, so the step's
/// title block and buttons need a parent that fills the window.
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
        .bottom(px(strip::HEIGHT + NAV_GAP + NAV + theme::SPACE_7))
        .child(div().id("onboarding-body").size_full().overflow_y_scroll().child(body))
}

/// The title and the line under it, rising in, then the body.
pub fn screen(clock: Clock, heading: &str, line: Option<&str>, body: impl IntoElement) -> Div {
    frame(
        div()
            .child(rise(clock, 0.0, title(heading, 32.0, 38.0, theme::ink(), Align::Left)))
            .children(line.map(|line| rise(clock, 0.07, subline(line, 640.0))))
            .child(body),
    )
}

/// The welcome screens' headline lines, in `color`.
pub fn display(text: &str, color: Hsla, align: Align) -> Div {
    title(text, 40.0, 46.0, color, align)
}

/// A title at `size`, tracked tighter the bigger it is, since GPUI draws text without any.
fn title(text: &str, size: f32, line_height: f32, color: Hsla, align: Align) -> Div {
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
            align,
        },
    )
}

pub fn subline(text: &str, width: f32) -> Div {
    div()
        .mt(px(theme::SPACE_6))
        .max_w(px(width))
        .text_size(px(16.0))
        .line_height(px(24.0))
        .text_color(theme::muted())
        .child(SharedString::from(text.to_string()))
}

/// The wordmark, `height` tall.
pub fn wordmark(height: f32) -> impl IntoElement {
    svg()
        .path("images/playhead-logo.svg")
        .flex_none()
        .w(px(height * theme::LOGO_WIDTH / theme::LOGO_HEIGHT))
        .h(px(height))
        .text_color(theme::ink())
}

/// The small wordmark in the top corner of the steps that don't open with the big one.
pub fn corner_mark() -> impl IntoElement {
    div()
        .absolute()
        .top(px(21.0))
        .right(px(SIDE - 4.0))
        .opacity(0.55)
        .child(wordmark(17.0))
}

/// The yellow button that moves on, with its arrow.
pub fn cta(label: &'static str, handler: Handler) -> impl IntoElement {
    no_drag(div())
        .id("onboarding-next")
        .flex_none()
        .h(px(NAV))
        .pl(px(24.0))
        .pr(px(20.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .rounded_full()
        .bg(theme::brand())
        .text_color(theme::on_brand())
        .text_size(px(15.5))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(|button| button.opacity(0.88))
        .active(|button| button.opacity(0.75))
        .on_click(handler)
        .child(label)
        .child(icon_stroke(Icon::ArrowRight, 17.0, theme::on_brand(), 2.4))
}

/// The buttons above the strip: a quiet one on the left (Back or Skip), an optional note, and
/// the yellow one that moves on.
pub fn nav(
    clock: Clock,
    back: Option<(&'static str, Handler)>,
    note: Option<SharedString>,
    next: (&'static str, Handler),
) -> Div {
    let left = back.map(|(label, handler)| {
        Button::new("onboarding-back", label)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Large)
            .on_click(handler)
            .into_any_element()
    });
    div()
        .absolute()
        .left(px(SIDE - theme::SPACE_5))
        .right(px(SIDE))
        .bottom(px(strip::HEIGHT + NAV_GAP))
        .h(px(NAV))
        .child(
            fade(
                clock,
                0.2,
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(theme::SPACE_6))
                    .child(div().children(left))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::SPACE_7))
                            .children(note.map(|note| {
                                div()
                                    .text_style(TextStyle::Caption)
                                    .text_color(theme::muted())
                                    .child(note)
                            }))
                            .child(cta(next.0, next.1)),
                    ),
            )
            .size_full(),
        )
}

/// A card of settings rows under a heading.
pub fn panel(heading: &'static str, rows: Vec<AnyElement>) -> Div {
    let count = rows.len();
    div()
        .flex()
        .flex_col()
        .h_full()
        .px(px(theme::SPACE_7))
        .pt(px(18.0))
        .pb(px(theme::SPACE_2))
        .rounded(px(16.0))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::ground())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().size(px(6.0)).rounded_full().bg(theme::brand()))
                .child(
                    div()
                        .text_style(TextStyle::Footnote)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(heading),
                ),
        )
        .children(rows.into_iter().enumerate().map(move |(index, row)| {
            div()
                .when(index + 1 < count, |row| row.border_b_1().border_color(theme::hairline()))
                .child(row)
        }))
}

/// One row: what it is, a line about it, and its control.
pub fn row(title: &str, line: &str, control: impl IntoElement) -> AnyElement {
    rows::row(rows::text(title.to_string(), line.to_string()), Some(control.into_any_element()))
        .px_0()
        .into_any_element()
}
