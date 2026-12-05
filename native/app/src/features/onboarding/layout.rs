//! What every onboarding screen is built from: a large title with a line under it, the body,
//! the row of buttons above the strip, and the panels of settings rows the choices sit in.

use gpui_kit::{
    div, prelude::*, px, AnyElement, App, ClickEvent, Div, FontWeight, IntoElement,
    ParentElement, SharedString, Styled, Window,
};

use super::strip;
use crate::features::settings::rows;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::button::ButtonSize;
use crate::widgets::segmented::Segmented;
use crate::widgets::{Button, ButtonVariant};

pub const SIDE: f32 = 72.0;
pub const TOP: f32 = 72.0;
const NAV: f32 = 40.0;
const NAV_GAP: f32 = 26.0;

pub type Handler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// One step's whole area. Absolute children sit against their parent in GPUI, so the step's
/// title block and buttons need a parent that fills the window.
pub fn page() -> Div {
    div().absolute().inset_0()
}

/// The title, the line under it, and the body, scrolling above the buttons if the window is
/// short.
pub fn screen(title: &str, line: &str, body: impl IntoElement) -> Div {
    div()
        .absolute()
        .left(px(SIDE))
        .right(px(SIDE))
        .top(px(TOP))
        .bottom(px(strip::HEIGHT + NAV_GAP + NAV + theme::SPACE_6))
        .child(
            div()
                .id("onboarding-body")
                .size_full()
                .overflow_y_scroll()
                .child(heading(title, 40.0, 44.0))
                .child(
                    div()
                        .mt(px(theme::SPACE_5))
                        .max_w(px(620.0))
                        .text_size(px(15.0))
                        .line_height(px(22.0))
                        .text_color(theme::muted())
                        .child(SharedString::from(line.to_string())),
                )
                .child(body),
        )
}

pub fn heading(text: &str, size: f32, line: f32) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(line))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::ink())
        .child(SharedString::from(text.to_string()))
}

/// The buttons above the strip: a quiet one on the left (Back or Skip), an optional note, and
/// the one that moves on.
pub fn nav(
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
                .child(
                    Button::new("onboarding-next", next.0)
                        .variant(ButtonVariant::Primary)
                        .size(ButtonSize::Large)
                        .on_click(next.1),
                ),
        )
}

/// A card of settings rows under a quiet heading.
pub fn panel(heading: &'static str, rows: Vec<AnyElement>) -> Div {
    let count = rows.len();
    div()
        .flex()
        .flex_col()
        .px(px(theme::SPACE_7))
        .pt(px(theme::SPACE_6))
        .pb(px(theme::SPACE_2))
        .rounded(px(theme::RADIUS_LG))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::ground())
        .child(
            div()
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child(heading),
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

/// The theme choice, for everyone whatever they picked.
pub fn theme_bar(line: &'static str, selected: usize, on_change: impl Fn(usize, &mut Window, &mut App) + 'static) -> Div {
    div()
        .mt(px(theme::SPACE_5))
        .h(px(54.0))
        .px(px(theme::SPACE_7))
        .flex()
        .items_center()
        .gap(px(theme::SPACE_6))
        .rounded(px(theme::RADIUS_LG))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::ground())
        .child(div().text_style(TextStyle::Body).child("Theme"))
        .child(
            div()
                .flex_1()
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child(line),
        )
        .child(
            Segmented::new("onboarding-theme", 64.0)
                .options(["Auto", "Light", "Dark"])
                .selected(selected)
                .on_change(on_change),
        )
}
