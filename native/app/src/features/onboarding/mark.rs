//! The app icon's waveform, drawn live: rounded bars either side of the yellow marker with a dot
//! at each end. On the welcome screens the bars grow out from the marker and then keep breathing,
//! as if something were playing; a folder being read gets a small version of the same.

use gpui_kit::{div, px, Div, IntoElement, ParentElement, Styled};

use super::motion::{ease_back, ease_out, Clock};
use crate::theme;

/// The icon's bars, left to right, as a share of the tallest. The marker sits between the tenth
/// and the eleventh.
const BARS: [f32; 20] = [
    0.08, 0.16, 0.29, 0.43, 0.56, 0.74, 1.0, 0.74, 0.46, 0.24, 0.24, 0.46, 0.86, 1.0, 0.86, 0.56,
    0.43, 0.29, 0.16, 0.08,
];
/// The marker against the tallest bar, as in the icon.
const MARKER: f32 = 1.65;

/// The hero mark, `width` wide; its height is `hero_height(width)`.
pub fn hero(clock: Clock, width: f32) -> Div {
    let pitch = width / BARS.len() as f32;
    let bar = (pitch * 0.56).round().max(3.0);
    let tall = width * 0.5;
    let dot = (bar * 1.05).round();
    let height = hero_height(width);
    let middle = height / 2.0;
    let settle = ease_out(clock.at(1.1, 1.0)) * clock.alive();

    let bars = BARS.iter().enumerate().map(|(index, share)| {
        let from_marker = (index as f32 - 9.5).abs();
        let grow = ease_back(clock.at(0.18 + from_marker * 0.04, 0.7));
        let i = index as f32;
        let breathe = 0.08 * (clock.live * 2.3 + i * 0.9).sin()
            + 0.05 * (clock.live * 3.7 + i * 1.9).sin();
        let h = (tall * share * grow * (1.0 + breathe * settle)).max(bar * grow.min(1.0));
        div()
            .absolute()
            .left(px(i * pitch + (pitch - bar) / 2.0))
            .top(px(middle - h / 2.0))
            .w(px(bar))
            .h(px(h))
            .rounded_full()
            .bg(theme::ink())
    });

    let reach = ease_out(clock.at(0.0, 0.55));
    let line = (tall * MARKER - dot) * reach;
    let line_w = (bar * 0.24).max(2.0);
    let pop = ease_back(clock.at(0.42, 0.45));
    let end = |top: f32| {
        let size = dot * pop;
        div()
            .absolute()
            .left(px(width / 2.0 - size / 2.0))
            .top(px(top - size / 2.0))
            .size(px(size))
            .rounded_full()
            .bg(theme::brand())
    };

    div()
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .children(bars)
        .child(
            div()
                .absolute()
                .left(px(width / 2.0 - line_w / 2.0))
                .top(px(middle - line / 2.0))
                .w(px(line_w))
                .h(px(line))
                .rounded_full()
                .bg(theme::brand()),
        )
        .child(end(middle - tall * MARKER / 2.0 + dot / 2.0))
        .child(end(middle + tall * MARKER / 2.0 - dot / 2.0))
}

pub fn hero_height(width: f32) -> f32 {
    width * 0.5 * MARKER
}

/// Four bars bouncing, `size` square: something is being read.
pub fn busy(clock: Clock, size: f32) -> impl IntoElement {
    let bar = (size / 7.0).round().max(2.0);
    let gap = (size - bar * 4.0) / 3.0;
    div()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .gap(px(gap))
        .children((0..4).map(move |index| {
            let i = index as f32;
            let level = 0.35 + 0.65 * (clock.live * 5.5 + i * 1.3).sin().abs() * clock.alive()
                + if clock.reduced { 0.3 + i * 0.1 } else { 0.0 };
            div()
                .w(px(bar))
                .h(px((size * level.min(1.0)).max(bar)))
                .rounded_full()
                .bg(theme::brand())
        }))
}

/// The mark at rest and small, for empty states.
pub fn still(width: f32) -> impl IntoElement {
    hero(
        Clock {
            t: 10.0,
            live: 0.0,
            reduced: true,
        },
        width,
    )
}
