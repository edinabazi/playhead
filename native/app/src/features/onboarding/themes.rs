//! The theme choice as three small Playhead windows drawn in each theme's own tokens: a sidebar,
//! the player with its progress line, and a few tracks. Auto shows dark and light side by side, and
//! a desktop that offers its colours gets a fourth.

use gpui_kit::{
    div, prelude::*, px, relative, App, Div, FontWeight, ParentElement, SharedString, Styled,
    Window,
};

use playhead_model::settings::{Appearance, ThemePreference};

use super::motion::{rise, Clock};
use crate::theme::{self, palette::Palette, TextStyle, TypeStyled};
use crate::widgets::icon::{icon_stroke, Icon};
use crate::window::no_drag;

/// The previews are drawn at 144 by 92 and scaled up by this to fill a step of their own.
const SCALE: f32 = 1.45;
/// The same, when the desktop's colours make a fourth.
const SCALE_OF_FOUR: f32 = 1.2;
const PREVIEW_W: f32 = 144.0;
const PREVIEW_H: f32 = 92.0;
const RADIUS: f32 = 12.0;

/// A short rounded line standing in for a word.
fn word(width: f32, color: gpui_kit::Hsla, scale: f32) -> Div {
    div().flex_none().w(px(width * scale)).h(px(3.0 * scale)).rounded_full().bg(color)
}

/// A square standing in for artwork.
fn art(size: f32, palette: &Palette, scale: f32) -> Div {
    div().flex_none().size(px(size * scale)).rounded(px(2.0 * scale)).bg(palette.wash)
}

/// The whole tiny window in `palette`, without its outer fill so the corners stay round.
fn window(palette: &Palette, scale: f32) -> Div {
    let track = |width: f32| {
        div()
            .flex()
            .items_center()
            .gap(px(4.0 * scale))
            .child(art(8.0, palette, scale))
            .child(word(width, palette.muted, scale))
    };
    div()
        .size_full()
        .p(px(5.0 * scale))
        .flex()
        .gap(px(5.0 * scale))
        .child(
            div()
                .w(px(28.0 * scale))
                .pt(px(5.0 * scale))
                .flex()
                .flex_col()
                .gap(px(5.0 * scale))
                .child(word(20.0, palette.ink, scale))
                .child(word(16.0, palette.line_strong, scale))
                .child(word(18.0, palette.line_strong, scale))
                .child(word(14.0, palette.line_strong, scale)),
        )
        .child(
            div()
                .flex_1()
                .rounded(px(5.0 * scale))
                .bg(palette.ground)
                .p(px(6.0 * scale))
                .flex()
                .flex_col()
                .gap(px(5.0 * scale))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0 * scale))
                        .child(art(14.0, palette, scale))
                        .child(div().flex().flex_col().gap(px(3.0 * scale)).child(word(34.0, palette.ink, scale)).child(word(22.0, palette.muted, scale))),
                )
                .child(
                    div()
                        .relative()
                        .h(px(6.0 * scale))
                        .flex()
                        .items_center()
                        .child(div().w(relative(0.4)).h(px(2.0 * scale)).bg(palette.ink))
                        .child(div().flex_1().h(px(2.0 * scale)).bg(palette.line_strong))
                        .child(div().absolute().left(relative(0.4)).top_0().w(px(2.0 * scale)).h(px(6.0 * scale)).rounded_full().bg(palette.brand)),
                )
                .child(track(36.0))
                .child(track(28.0))
                .child(track(32.0)),
        )
}

/// One theme's window, `width` of the preview, showing its part from `offset` on, with its
/// outer corners rounded so its fill never pokes past the border.
fn part(palette: &Palette, scale: f32, width: f32, offset: f32, left: bool, right: bool) -> Div {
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
                .w(px(PREVIEW_W * scale))
                .h(px(PREVIEW_H * scale))
                .child(window(palette, scale)),
        )
}

/// The preview, ringed in ink when it's the one picked. The ring is drawn over the window, so
/// the previews line up with the label above and nothing shows past their corners.
fn preview(theme: ThemePreference, scale: f32, on: bool) -> Div {
    let whole = PREVIEW_W * scale;
    let half = whole / 2.0;
    let (dark, light) = (
        theme::palette_for(Appearance::Dark),
        theme::palette_for(Appearance::Light),
    );
    let one = |palette: &Palette| part(palette, scale, whole, 0.0, true, true);
    let body = div().relative().flex().w(px(whole)).h(px(PREVIEW_H * scale));
    let body = match theme {
        ThemePreference::Auto => body
            .child(part(dark, scale, half, 0.0, true, false))
            .child(part(light, scale, half, half, false, true)),
        ThemePreference::Light => body.child(one(light)),
        ThemePreference::Dark => body.child(one(dark)),
        ThemePreference::Desktop => body.child(match theme::desktop::preview() {
            Some(palette) => one(&palette),
            None => one(dark),
        }),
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

/// A card for each theme there is to choose; `pick` gets the one clicked.
pub fn picker(
    clock: Clock,
    delay: f32,
    selected: ThemePreference,
    pick: impl Fn(ThemePreference, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    let desktop = theme::desktop::name();
    let themes = ThemePreference::offered(desktop.is_some());
    let (scale, gap) = if desktop.is_some() {
        (SCALE_OF_FOUR, theme::SPACE_6)
    } else {
        (SCALE, theme::SPACE_8)
    };
    div().flex().gap(px(gap)).children(themes.into_iter().enumerate().map(|(index, theme)| {
        let on = theme == selected;
        let name = match (theme, &desktop) {
            (ThemePreference::Desktop, Some(name)) => name.clone(),
            _ => theme.label().into(),
        };
        let pick = pick.clone();
        let card = no_drag(div())
            .id(SharedString::from(format!("onboarding-theme-{index}")))
            .flex()
            .flex_col()
            .gap(px(theme::SPACE_3))
            .cursor_pointer()
            .on_click(move |_, window, cx| pick(theme, window, cx))
            .child(preview(theme, scale, on))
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
                    .child(name),
            );
        rise(clock, delay + index as f32 * 0.05, card)
    }))
}
