//! The theme choice as three small Playhead windows drawn in each theme's own tokens: a sidebar,
//! the player with its progress line, and a few tracks. Auto shows dark and light side by side.

use gpui_kit::{
    div, prelude::*, px, relative, App, Div, FontWeight, ParentElement, SharedString, Styled,
    Window,
};

use playhead_model::settings::Appearance;

use super::motion::{rise, Clock};
use crate::theme::{self, palette::Palette, TextStyle, TypeStyled};
use crate::widgets::icon::{icon_stroke, Icon};
use crate::window::no_drag;

const NAMES: [&str; 3] = ["Auto", "Light", "Dark"];
const PREVIEW_W: f32 = 144.0;
const PREVIEW_H: f32 = 92.0;
const RADIUS: f32 = 10.0;

/// A short rounded line standing in for a word.
fn word(width: f32, color: gpui_kit::Hsla) -> Div {
    div().flex_none().w(px(width)).h(px(3.0)).rounded_full().bg(color)
}

/// A square standing in for artwork.
fn art(size: f32, palette: &Palette) -> Div {
    div().flex_none().size(px(size)).rounded(px(2.0)).bg(palette.wash)
}

/// The whole tiny window in `palette`, without its outer fill so the corners stay round.
fn window(palette: &'static Palette) -> Div {
    let track = |width: f32| {
        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(art(8.0, palette))
            .child(word(width, palette.muted))
    };
    div()
        .size_full()
        .p(px(5.0))
        .flex()
        .gap(px(5.0))
        .child(
            div()
                .w(px(28.0))
                .pt(px(5.0))
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(word(20.0, palette.ink))
                .child(word(16.0, palette.line_strong))
                .child(word(18.0, palette.line_strong))
                .child(word(14.0, palette.line_strong)),
        )
        .child(
            div()
                .flex_1()
                .rounded(px(5.0))
                .bg(palette.ground)
                .p(px(6.0))
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .child(art(14.0, palette))
                        .child(div().flex().flex_col().gap(px(3.0)).child(word(34.0, palette.ink)).child(word(22.0, palette.muted))),
                )
                .child(
                    div()
                        .relative()
                        .h(px(6.0))
                        .flex()
                        .items_center()
                        .child(div().w(relative(0.4)).h(px(2.0)).bg(palette.ink))
                        .child(div().flex_1().h(px(2.0)).bg(palette.line_strong))
                        .child(div().absolute().left(relative(0.4)).top_0().w(px(2.0)).h(px(6.0)).rounded_full().bg(palette.brand)),
                )
                .child(track(36.0))
                .child(track(28.0))
                .child(track(32.0)),
        )
}

/// One theme's window, `width` of the preview, showing its part from `offset` on, with its
/// outer corners rounded so its fill never pokes past the border.
fn part(appearance: Appearance, width: f32, offset: f32, left: bool, right: bool) -> Div {
    let palette = theme::palette_for(appearance);
    div()
        .relative()
        .w(px(width))
        .h_full()
        .overflow_hidden()
        .bg(palette.frame)
        .when(left, |part| part.rounded_l(px(RADIUS)))
        .when(right, |part| part.rounded_r(px(RADIUS)))
        .child(
            div()
                .absolute()
                .left(px(-offset))
                .top_0()
                .w(px(PREVIEW_W))
                .h(px(PREVIEW_H))
                .child(window(palette)),
        )
}

/// The preview, ringed in ink when it's the one picked. The ring is drawn over the window, so
/// the previews line up with the label above and nothing shows past their corners.
fn preview(index: usize, on: bool) -> Div {
    let half = PREVIEW_W / 2.0;
    let body = div().relative().flex().w(px(PREVIEW_W)).h(px(PREVIEW_H));
    let body = match index {
        0 => body
            .child(part(Appearance::Dark, half, 0.0, true, false))
            .child(part(Appearance::Light, half, half, false, true)),
        1 => body.child(part(Appearance::Light, PREVIEW_W, 0.0, true, true)),
        _ => body.child(part(Appearance::Dark, PREVIEW_W, 0.0, true, true)),
    };
    body.child(
        div().absolute().inset_0().rounded(px(RADIUS)).map(|ring| {
            if on {
                ring.border_2().border_color(theme::ink())
            } else {
                ring.border_1().border_color(theme::hairline())
            }
        }),
    )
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
                    .justify_center()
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

/// The theme section, centred: its label and the cards.
pub fn section(
    clock: Clock,
    delay: f32,
    selected: usize,
    pick: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .child(rise(clock, delay, super::layout::label_centred("Theme")))
        .child(div().mt(px(theme::SPACE_3)).child(picker(clock, delay + 0.05, selected, pick)))
}
