//! The theme choice as three small previews of the app, so picking one shows what you get:
//! the mark on a dark window, on a light one, and on both halves for Auto.

use gpui_kit::{
    div, prelude::*, px, App, Div, FontWeight, Hsla, ParentElement,
    SharedString, Styled, Window,
};

use playhead_model::settings::Appearance;

use super::motion::{rise, Clock};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon_stroke, Icon};
use crate::window::no_drag;

const NAMES: [&str; 3] = ["Auto", "Light", "Dark"];
/// Either side of the marker, which sits between the fourth and the fifth.
const BARS: [f32; 8] = [0.3, 0.55, 1.0, 0.5, 0.5, 0.9, 0.6, 0.3];
const PREVIEW_W: f32 = 128.0;
const PREVIEW_H: f32 = 76.0;

struct Look {
    ground: Hsla,
    bars: Hsla,
    marker: Hsla,
}

/// A theme's own tokens, whichever theme the app is showing now.
fn look(appearance: Appearance) -> Look {
    let palette = theme::palette_for(appearance);
    Look { ground: palette.ground, bars: palette.ink, marker: palette.brand }
}

fn dark() -> Look {
    look(Appearance::Dark)
}

fn light() -> Look {
    look(Appearance::Light)
}

/// A slice of window in `look`, `width` wide, with the mark centred on the whole preview.
fn half(look: Look, width: f32, offset: f32) -> Div {
    let pitch = 9.0;
    let centre = PREVIEW_W / 2.0 - offset;
    div()
        .relative()
        .w(px(width))
        .h_full()
        .overflow_hidden()
        .bg(look.ground)
        .children(BARS.iter().enumerate().map(|(index, share)| {
            let h = 34.0 * share;
            div()
                .absolute()
                .left(px(centre + (index as f32 - 3.5) * pitch - 2.0))
                .top(px(PREVIEW_H / 2.0 - h / 2.0))
                .w(px(4.0))
                .h(px(h))
                .rounded_full()
                .bg(look.bars)
        }))
        .child(
            div()
                .absolute()
                .left(px(centre - 1.0))
                .top(px(PREVIEW_H / 2.0 - 25.0))
                .w(px(2.0))
                .h(px(50.0))
                .rounded_full()
                .bg(look.marker),
        )
}

/// The preview, ringed in ink when it's the one picked. The ring is its own border rather than
/// one around it, so the previews line up with the label above and nothing clips it.
fn preview(index: usize, on: bool) -> Div {
    let frame = div()
        .flex()
        .w(px(PREVIEW_W))
        .h(px(PREVIEW_H))
        .rounded(px(9.0))
        .overflow_hidden()
        .map(|frame| {
            if on {
                frame.border_2().border_color(theme::ink())
            } else {
                frame
                    .border_1()
                    .border_color(theme::hairline())
                    .hover(|frame| frame.border_color(theme::line_strong()))
            }
        });
    match index {
        0 => frame
            .child(half(dark(), PREVIEW_W / 2.0, 0.0))
            .child(half(light(), PREVIEW_W / 2.0, PREVIEW_W / 2.0)),
        1 => frame.child(half(light(), PREVIEW_W, 0.0)),
        _ => frame.child(half(dark(), PREVIEW_W, 0.0)),
    }
}

/// The three cards; `pick` gets the index of the one clicked.
pub fn picker(
    clock: Clock,
    delay: f32,
    selected: usize,
    pick: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    div().flex().gap(px(theme::SPACE_5)).children(NAMES.iter().enumerate().map(|(index, name)| {
        let on = index == selected;
        let pick = pick.clone();
        let card = no_drag(div())
            .id(SharedString::from(format!("onboarding-theme-{index}")))
            .flex()
            .flex_col()
            .gap(px(theme::SPACE_3))
            .cursor_pointer()
            .on_click(move |_, window, cx| pick(index, window, cx))
            .child(preview(index, on))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_style(TextStyle::Footnote)
                    .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .text_color(if on { theme::ink() } else { theme::muted() })
                    .when(on, |label| label.child(icon_stroke(Icon::Check, 13.0, theme::ink(), 2.5)))
                    .child(*name),
            );
        rise(clock, delay + index as f32 * 0.05, card)
    }))
}

/// The theme section: its label and the cards.
pub fn section(
    clock: Clock,
    delay: f32,
    selected: usize,
    pick: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    div()
        .flex()
        .flex_col()
        .child(rise(clock, delay, super::layout::label("Theme")))
        .child(div().mt(px(theme::SPACE_3)).child(picker(clock, delay + 0.05, selected, pick)))
}
