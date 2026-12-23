//! A folder being read: four small bars bouncing in the brand colour, the app icon's waveform
//! in miniature.

use gpui_kit::{canvas, div, px, IntoElement, ParentElement, Styled};

use super::motion::Clock;
use crate::theme;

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
        .child(
            // Only while it is on screen does anything need another frame.
            canvas(
                move |_, window, _| {
                    if !clock.reduced {
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_0(),
        )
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
