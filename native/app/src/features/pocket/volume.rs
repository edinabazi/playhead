//! The pocket player's volume: the speaker (click to mute), a slim line with a knob to drag or
//! click, and the percentage.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    canvas, div, fill, point, prelude::*, px, size, App, Bounds, DispatchPhase, ElementId, Entity,
    IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, RenderOnce,
    Styled, Window,
};

use crate::stores::PlaybackStore;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::{Icon, IconButton};

const LINE: f32 = 3.0;
const KNOB: f32 = 11.0;
const HIT: f32 = 20.0;
const VALUE_WIDTH: f32 = 36.0;

#[derive(IntoElement)]
pub struct VolumeLine {
    pub volume: f64,
    /// 2.0 while volume boost is on.
    pub max: f64,
    pub muted: bool,
    pub playback: Entity<PlaybackStore>,
}

fn value_at(bounds: Bounds<Pixels>, x: Pixels, max: f64) -> f64 {
    let width = f32::from(bounds.size.width) - KNOB;
    if width <= 0.0 {
        return 0.0;
    }
    let at = (f32::from(x - bounds.origin.x) - KNOB / 2.0) / width;
    (f64::from(at.clamp(0.0, 1.0)) * max * 100.0).round() / 100.0
}

fn paint(bounds: Bounds<Pixels>, share: f32, muted: bool, window: &mut Window) {
    let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let travel = f32::from(bounds.size.width) - KNOB;
    let middle = top + f32::from(bounds.size.height) / 2.0;
    let line = |x: f32, w: f32, color| {
        fill(
            Bounds::new(point(px(x), px(middle - LINE / 2.0)), size(px(w), px(LINE))),
            color,
        )
        .corner_radii(px(LINE / 2.0))
    };
    let knob_x = left + share * travel;
    window.paint_quad(line(left + KNOB / 2.0, travel, theme::line_strong()));
    let ink = if muted { theme::faint() } else { theme::ink() };
    window.paint_quad(line(left + KNOB / 2.0, share * travel, ink));
    window.paint_quad(
        fill(
            Bounds::new(
                point(px(knob_x), px(middle - KNOB / 2.0)),
                size(px(KNOB), px(KNOB)),
            ),
            ink,
        )
        .corner_radii(px(KNOB / 2.0)),
    );
}

impl RenderOnce for VolumeLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = if self.muted { 0.0 } else { self.volume };
        let share = (shown / self.max).clamp(0.0, 1.0) as f32;
        let speaker = match shown {
            v if v <= 0.0 => Icon::VolumeX,
            v if v < 0.5 => Icon::Volume1,
            _ => Icon::Volume2,
        };
        let dragging =
            window.use_keyed_state(ElementId::Name("pocket-volume-drag".into()), cx, |_, _| {
                false
            });
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let (paint_at, down_at) = (bounds.clone(), bounds);
        let (mute, down, moved) = (self.playback.clone(), self.playback.clone(), self.playback);
        let (down_drag, move_drag, up_drag) = (dragging.clone(), dragging.clone(), dragging);
        let (max, muted) = (self.max, self.muted);
        div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_3))
            .child(
                IconButton::new("pocket-mute", speaker)
                    .size(26.0)
                    .icon_size(15.0)
                    .tooltip(if muted { "Unmute" } else { "Mute" })
                    .on_click(move |_, _, cx| {
                        mute.update(cx, |playback, cx| playback.toggle_mute(cx))
                    }),
            )
            .child(
                div()
                    .id("pocket-volume")
                    .flex_1()
                    .h(px(HIT))
                    .cursor_pointer()
                    .child(
                        canvas(
                            move |bounds, _, _| paint_at.set(bounds),
                            move |bounds, _, window, _| {
                                paint(bounds, share, muted, window);
                                let move_drag = move_drag.clone();
                                let moved = moved.clone();
                                window.on_mouse_event(
                                    move |event: &MouseMoveEvent, phase, _, cx| {
                                        if phase != DispatchPhase::Capture || !*move_drag.read(cx) {
                                            return;
                                        }
                                        if event.pressed_button != Some(MouseButton::Left) {
                                            move_drag.update(cx, |dragging, _| *dragging = false);
                                            return;
                                        }
                                        let value = value_at(bounds, event.position.x, max);
                                        moved.update(cx, |playback, cx| {
                                            playback.set_volume(value, cx)
                                        });
                                    },
                                );
                                let up_drag = up_drag.clone();
                                window.on_mouse_event(
                                    move |event: &MouseUpEvent, phase, _, cx| {
                                        if phase == DispatchPhase::Capture
                                            && event.button == MouseButton::Left
                                            && *up_drag.read(cx)
                                        {
                                            up_drag.update(cx, |dragging, _| *dragging = false);
                                        }
                                    },
                                );
                            },
                        )
                        .size_full(),
                    )
                    .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                        down_drag.update(cx, |dragging, _| *dragging = true);
                        let value = value_at(down_at.get(), event.position.x, max);
                        down.update(cx, |playback, cx| {
                            // Grabbing the line while muted means "play at this level".
                            if playback.is_muted() {
                                playback.toggle_mute(cx);
                            }
                            playback.set_volume(value, cx);
                        });
                    }),
            )
            .child(
                div()
                    .w(px(VALUE_WIDTH))
                    .flex()
                    .justify_end()
                    .text_style(TextStyle::Caption)
                    .font_family(theme::mono_family())
                    .text_color(theme::faint())
                    .child(format!("{}%", (shown * 100.0).round() as i64)),
            )
    }
}
