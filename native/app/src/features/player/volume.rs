//! The volume scrubber (`SliderComfortable variant="scrubber"`): a 152 × 28 pill with the speaker
//! icon, a soft fill and the percentage; drag or click anywhere to set.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    canvas, div, prelude::*, px, relative, App, Bounds, Entity, IntoElement, MouseButton,
    ParentElement, Pixels, RenderOnce, Styled, Window,
};

use crate::stores::PlaybackStore;
use crate::theme;
use crate::widgets::icon::{icon, Icon};

pub const VOLUME_WIDTH: f32 = 152.0;

#[derive(IntoElement)]
pub struct VolumeScrubber {
    pub volume: f64,
    pub max: f64,
    pub muted: bool,
    pub playback: Entity<PlaybackStore>,
}

fn value_at(bounds: &Cell<Bounds<Pixels>>, x: Pixels, max: f64) -> f64 {
    let bounds = bounds.get();
    let width = f32::from(bounds.size.width).max(1.0);
    let fraction = (f32::from(x - bounds.origin.x) / width).clamp(0.0, 1.0) as f64;
    (fraction * max * 100.0).round() / 100.0
}

impl RenderOnce for VolumeScrubber {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let paint_bounds = bounds.clone();
        let (down_bounds, drag_bounds) = (bounds.clone(), bounds);
        let (down, drag, mute) = (self.playback.clone(), self.playback.clone(), self.playback);
        let max = self.max;
        let shown = if self.muted { 0.0 } else { self.volume };
        let fill = (shown / max).clamp(0.0, 1.0) as f32;
        let speaker = if self.muted || shown == 0.0 {
            Icon::VolumeX
        } else {
            Icon::Volume2
        };
        div()
            .id("volume")
            .relative()
            .flex()
            .w(px(VOLUME_WIDTH))
            .h(px(28.0))
            .items_center()
            .gap(px(12.0))
            .px(px(16.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(theme::white(0.10))
            .bg(theme::white(0.045))
            .overflow_hidden()
            .text_size(px(13.0))
            .text_color(theme::text_secondary())
            .child(
                canvas(
                    move |bounds, _, _| paint_bounds.set(bounds),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(relative(fill))
                    .bg(theme::white(0.08)),
            )
            .child(
                div()
                    .id("mute")
                    .child(icon(speaker, 15.0, theme::text_secondary()))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, _, cx| {
                        mute.update(cx, |playback, cx| playback.toggle_mute(cx))
                    }),
            )
            .child(div().flex_1())
            .child(format!("{}%", (shown * 100.0).round()))
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                let value = value_at(&down_bounds, event.position.x, max);
                down.update(cx, |playback, cx| playback.set_volume(value, cx));
            })
            .on_mouse_move(move |event, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    let value = value_at(&drag_bounds, event.position.x, max);
                    drag.update(cx, |playback, cx| playback.set_volume(value, cx));
                }
            })
    }
}
