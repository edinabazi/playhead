//! The volume scrubber (`SliderComfortable variant="scrubber"`): a 152 × 28 pill with the speaker
//! icon, a soft fill and the percentage; drag or click anywhere to set. Hovering lights the icon
//! and value, tints the span from the fill to the pointer, and after 100 ms shows the value
//! there in a bubble. The fill springs to clicks and outside changes and follows drags directly.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    canvas, div, prelude::*, px, App, Bounds, DispatchPhase, ElementId, Entity, Hsla, IntoElement,
    MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, RenderOnce, Styled, Window,
};
use playhead_model::motion::scrub::Scrub;

use crate::stores::PlaybackStore;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};
use crate::widgets::motion;

/// The pill, its speaker icon and the 100 % tick above it once boost goes past it.
const HEIGHT: f32 = 28.0;
const SPEAKER: f32 = 15.0;
const TICK_HEIGHT: f32 = 4.0;
const TICK_TOP: f32 = 6.0;
/// The value bubble: this far above the pill, centred in this width on the pointer.
const BUBBLE_RISE: f32 = 30.0;
const BUBBLE_WIDTH: f32 = 80.0;

pub const VOLUME_WIDTH: f32 = 152.0;

#[derive(IntoElement)]
pub struct VolumeScrubber {
    pub volume: f64,
    pub max: f64,
    pub muted: bool,
    pub playback: Entity<PlaybackStore>,
}

/// The value under `x`, in whole percent steps.
fn value_at(bounds: Bounds<Pixels>, x: Pixels, max: f64) -> f64 {
    (local_fraction(bounds, x) * max * 100.0).round() / 100.0
}

fn local_fraction(bounds: Bounds<Pixels>, x: Pixels) -> f64 {
    let width = f32::from(bounds.size.width).max(1.0);
    (f32::from(x - bounds.origin.x) / width).clamp(0.0, 1.0) as f64
}

impl RenderOnce for VolumeScrubber {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let max = self.max;
        let shown = if self.muted { 0.0 } else { self.volume };
        let fill = (shown / max).clamp(0.0, 1.0);
        let state = window.use_keyed_state(ElementId::Name("volume-scrub".into()), cx, |_, _| {
            Scrub::new(fill)
        });
        let now = motion::now();
        let reduced = motion::reduced(cx);
        let frame = state.update(cx, |scrub, _| scrub.frame(fill, max, now, reduced));
        if frame.animating {
            window.request_animation_frame();
        }
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let paint_bounds = bounds.clone();
        let speaker = if self.muted || shown == 0.0 {
            Icon::VolumeX
        } else {
            Icon::Volume2
        };
        let color = motion::mix(theme::muted(), theme::ink(), frame.lit);
        let width = VOLUME_WIDTH;
        let preview = band(
            frame.preview.0 * width,
            frame.preview.1 * width,
            width,
            theme::hover_tint(),
        )
        .opacity(frame.preview_opacity);
        let scrubber = div()
            .id("volume")
            .relative()
            .flex()
            .w(px(width))
            .h(px(HEIGHT))
            .items_center()
            .gap(px(theme::SPACE_5))
            .px(px(theme::SPACE_5))
            .rounded(px(theme::RADIUS_FULL))
            .bg(theme::hover_tint())
            .overflow_hidden()
            .text_style(TextStyle::Caption)
            .text_color(color)
            .child(
                canvas(
                    move |bounds, _, _| paint_bounds.set(bounds),
                    {
                        let move_state = state.clone();
                        let up_state = state.clone();
                        let drag_playback = self.playback.clone();
                        move |bounds, _, window, _| {
                            let move_state = move_state.clone();
                            let drag_playback = drag_playback.clone();
                            window.on_mouse_event(
                                move |event: &MouseMoveEvent, phase, _, cx| {
                                    if phase != DispatchPhase::Capture
                                        || !move_state.read(cx).is_pressed()
                                    {
                                        return;
                                    }
                                    if event.pressed_button != Some(MouseButton::Left) {
                                        move_state.update(cx, |scrub, cx| {
                                            scrub.release();
                                            cx.notify();
                                        });
                                        return;
                                    }
                                    let at = local_fraction(bounds, event.position.x);
                                    let value = value_at(bounds, event.position.x, max);
                                    move_state.update(cx, |scrub, cx| {
                                        scrub.pointer_at(at, true);
                                        cx.notify();
                                    });
                                    drag_playback
                                        .update(cx, |playback, cx| playback.set_volume(value, cx));
                                },
                            );
                            let up_state = up_state.clone();
                            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                                if phase == DispatchPhase::Capture
                                    && event.button == MouseButton::Left
                                    && up_state.read(cx).is_pressed()
                                {
                                    up_state.update(cx, |scrub, cx| {
                                        scrub.release();
                                        cx.notify();
                                    });
                                }
                            });
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(preview)
            .child(band(0.0, frame.fill * width, width, theme::wash_tint()))
            .child(
                div()
                    .id("mute")
                    .child(icon(speaker, SPEAKER, color))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click({
                        let playback = self.playback.clone();
                        move |_, _, cx| playback.update(cx, |playback, cx| playback.toggle_mute(cx))
                    }),
            )
            .child(div().flex_1())
            .child(format!("{}%", (shown * 100.0).round()));
        let scrubber = pointer(scrubber, &state, &bounds, &self.playback, max);
        // The bubble sits outside the clipped pill, above it, centred on the pointer.
        let bubble = frame.bubble.map(|(at, value, opacity, y)| {
            div()
                .absolute()
                .top(px(-BUBBLE_RISE + y))
                .left(px(at * width - BUBBLE_WIDTH / 2.0))
                .w(px(BUBBLE_WIDTH))
                .flex()
                .justify_center()
                .opacity(opacity)
                .child(
                    div()
                        .px(px(theme::SPACE_3))
                        .py(px(theme::SPACE_2))
                        .rounded(px(theme::RADIUS_SM))
                        .bg(theme::ink())
                        .text_style(TextStyle::Caption)
                        .text_color(theme::on_ink())
                        .child(format!("{}%", value.round())),
                )
        });
        // Above 100 %, a tick marks where 100 % is.
        let tick = (max > 1.0).then(|| {
            div()
                .absolute()
                .top(px(-TICK_TOP))
                .left(px(width / max as f32))
                .w(px(1.0))
                .h(px(TICK_HEIGHT))
                .bg(theme::line_strong())
        });
        div()
            .relative()
            .flex_none()
            .children(tick)
            .child(scrubber)
            .children(bubble)
    }
}

/// A straight-edged span of the pill from `left`, `width` wide. Electron clips plain rectangles
/// to the rounded pill; GPUI clips only to rectangles, so the span instead clips a whole pill
/// to itself: its ends curve only where they meet the pill's.
fn band(left: f32, width: f32, pill: f32, color: Hsla) -> gpui_kit::Div {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(left))
        .w(px(width))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(-left))
                .w(px(pill))
                .rounded(px(theme::RADIUS_FULL))
                .bg(color),
        )
}

/// Hover and press feed the scrubber's state; active drags track across the whole window.
fn pointer(
    scrubber: gpui_kit::Stateful<gpui_kit::Div>,
    state: &Entity<Scrub>,
    bounds: &Rc<Cell<Bounds<Pixels>>>,
    playback: &Entity<PlaybackStore>,
    max: f64,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let (hover, down, moved) = (state.clone(), state.clone(), state.clone());
    let (down_bounds, move_bounds) = (bounds.clone(), bounds.clone());
    let set = playback.clone();
    scrubber
        .on_hover(move |hovered, _, cx| {
            hover.update(cx, |scrub, cx| {
                scrub.hover(*hovered, motion::now());
                cx.notify();
            })
        })
        .on_mouse_down(MouseButton::Left, move |event, _, cx| {
            let value = value_at(down_bounds.get(), event.position.x, max);
            down.update(cx, |scrub, cx| {
                scrub.press(motion::now());
                cx.notify();
            });
            set.update(cx, |playback, cx| playback.set_volume(value, cx));
        })
        .on_mouse_move(move |event, _, cx| {
            if moved.read(cx).is_pressed() {
                return;
            }
            let at = local_fraction(move_bounds.get(), event.position.x);
            moved.update(cx, |scrub, cx| {
                scrub.pointer_at(at, false);
                cx.notify();
            });
        })
}
