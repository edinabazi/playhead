//! `TransparencySlider` (`SettingsControls.tsx` over `slider.tsx`, `valuePosition="tooltip"`):
//! an outlined 18 px track, a soft fill to the thumb's centre, a 16 px white thumb that springs
//! to clicks and follows drags, a tint from the thumb to the pointer while hovering, and the
//! value in a bubble above the thumb while the slider is hovered or pressed
//! (`playhead_model::motion::slider`).

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    canvas, div, prelude::*, px, relative, AnyElement, AppContext, Bounds, BoxShadow, Context,
    DragMoveEvent, ElementId, Entity, FontWeight, IntoElement, MouseButton, ParentElement, Pixels,
    Render, Styled, Window,
};
use playhead_model::motion::slider::SliderMotion;
use playhead_model::settings::TRANSPARENCY_RANGE;

use super::dialog::SettingsDialog;
use crate::theme;
use crate::widgets::motion;

/// The thumb's box; its centre travels from `THUMB / 2` to `width - THUMB / 2`.
const THUMB: f32 = 20.0;
const THUMB_REST: f32 = 16.0;
const TRACK_HEIGHT: f32 = 18.0;
const TRACK_INSET: f32 = (THUMB - TRACK_HEIGHT) / 2.0;
/// The space above the track the bubble rides in.
const TOP: f32 = 16.0;
const HEIGHT: f32 = THUMB + 16.0;

/// What the slider drags; it draws nothing.
#[derive(Clone)]
struct TransparencyDrag;

impl Render for TransparencyDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// The fraction of the thumb's travel under `x`.
fn travel_at(x: Pixels, bounds: Bounds<Pixels>) -> f64 {
    let usable = (f32::from(bounds.size.width) - THUMB).max(1.0);
    (f32::from(x - bounds.left() - px(THUMB / 2.0)) / usable).clamp(0.0, 1.0) as f64
}

fn value_at(fraction: f64) -> f64 {
    let (min, max) = TRANSPARENCY_RANGE;
    (min + fraction * (max - min)).round()
}

impl SettingsDialog {
    fn set_transparency(&mut self, value: f64, window: &mut Window, cx: &mut Context<Self>) {
        self.previewing = true;
        self.draft.appearance.app_transparency = value;
        (self.hooks.preview_transparency)(Some(value), window, cx);
        cx.notify();
    }
}

pub fn slider(
    this: &SettingsDialog,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let (min, max) = TRANSPARENCY_RANGE;
    let value = this.draft.appearance.app_transparency;
    let fraction = ((value - min) / (max - min)).clamp(0.0, 1.0);
    let state =
        window.use_keyed_state(ElementId::Name("transparency-slider".into()), cx, |_, _| {
            SliderMotion::new(fraction)
        });
    let (now, reduced) = (motion::now(), motion::reduced(cx));
    let frame = state.update(cx, |slider, _| {
        slider.frame(fraction, max - min, now, reduced)
    });
    if frame.animating {
        window.request_animation_frame();
    }
    let thumb = frame.thumb;
    // Inside the track, which starts `TRACK_INSET` in, thumb centres span this layer.
    let centres = |inset: f32| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(THUMB / 2.0 - inset))
            .right(px(THUMB / 2.0 - inset))
    };
    let edge = px(-(THUMB / 2.0 - TRACK_INSET));
    let preview = frame.preview.map(|span| {
        let tint = div()
            .absolute()
            .top_0()
            .bottom_0()
            .bg(theme::white(0.04))
            .opacity(frame.preview_opacity);
        let tint = if span.from_edge {
            tint.left(edge)
        } else {
            tint.left(relative(span.from))
        };
        if span.to_edge {
            tint.right(edge)
        } else {
            tint.right(relative(1.0 - span.to))
        }
    });
    let track = div()
        .absolute()
        .left(px(TRACK_INSET))
        .right(px(TRACK_INSET))
        .top(px(8.0 + TRACK_INSET))
        .h(px(TRACK_HEIGHT))
        .rounded_full()
        .border_1()
        .border_color(theme::white(0.2))
        .overflow_hidden()
        .child(
            centres(TRACK_INSET + 1.0)
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(edge)
                        .right(relative(1.0 - thumb))
                        .bg(theme::white(0.04)),
                )
                .children(preview),
        );
    let knob = centres(0.0).child(
        div()
            .absolute()
            .top(px(8.0 + (THUMB - THUMB_REST) / 2.0))
            .left(relative(thumb))
            .ml(px(-THUMB_REST / 2.0))
            .size(px(THUMB_REST))
            .rounded_full()
            .bg(gpui_kit::white())
            .shadow(vec![
                BoxShadow::new(px(0.0), px(1.0), theme::black(0.1)).blur_radius(px(2.0))
            ]),
    );
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let measured = bounds.clone();
    let area = div()
        .id("transparency-track")
        .absolute()
        .top(px(TOP))
        .left_0()
        .right_0()
        .h(px(HEIGHT))
        .cursor_ew_resize()
        .child(
            canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
                .absolute()
                .size_full(),
        )
        .child(track)
        .child(knob);
    let area = pointer(area, &state, &bounds, cx);
    let bubble = frame.bubble.map(|(opacity, y)| {
        div()
            .absolute()
            .top(px(-TOP + y))
            .left(px(THUMB / 2.0))
            .right(px(THUMB / 2.0))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(relative(thumb))
                    .ml(px(-40.0))
                    .w(px(80.0))
                    .flex()
                    .justify_center()
                    .opacity(opacity)
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(8.0))
                            .bg(theme::foreground())
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .line_height(px(16.0))
                            .text_color(theme::background())
                            .child(format!("{value}%")),
                    ),
            )
    });
    // The track hangs `TOP` below the slider's 36 px box, as in the renderer.
    div()
        .id("transparency-slider")
        .relative()
        .mt(px(16.0))
        .h(px(TOP + HEIGHT))
        .mb(px(-TOP))
        .on_hover({
            let state = state.clone();
            move |hovered, _, cx| {
                state.update(cx, |slider, cx| {
                    slider.hover(*hovered);
                    cx.notify();
                })
            }
        })
        .child(area)
        .children(bubble)
        .into_any_element()
}

/// Presses, drags and pointer moves over the track feed the slider's motion and set the value.
fn pointer(
    area: gpui_kit::Stateful<gpui_kit::Div>,
    state: &Entity<SliderMotion>,
    bounds: &Rc<Cell<Bounds<Pixels>>>,
    cx: &mut Context<SettingsDialog>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let (down, moved, up, up_out, dragged) = (
        state.clone(),
        state.clone(),
        state.clone(),
        state.clone(),
        state.clone(),
    );
    let (down_bounds, move_bounds) = (bounds.clone(), bounds.clone());
    area.on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
            let at = travel_at(event.position.x, down_bounds.get());
            down.update(cx, |slider, cx| {
                slider.press();
                slider.pointer_at(at, false);
                cx.notify();
            });
            this.set_transparency(value_at(at), window, cx);
        }),
    )
    .on_mouse_move(move |event, _, cx| {
        if cx.has_active_drag() {
            return;
        }
        let at = travel_at(event.position.x, move_bounds.get());
        moved.update(cx, |slider, cx| {
            slider.pointer_at(at, false);
            cx.notify();
        });
    })
    .on_mouse_up(MouseButton::Left, move |_, _, cx| {
        up.update(cx, |slider, cx| {
            slider.release();
            cx.notify();
        })
    })
    .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
        up_out.update(cx, |slider, cx| {
            slider.release();
            cx.notify();
        })
    })
    .on_drag(TransparencyDrag, |_, _, _, cx| cx.new(|_| TransparencyDrag))
    .on_drag_move(cx.listener(
        move |this, event: &DragMoveEvent<TransparencyDrag>, window, cx| {
            let at = travel_at(event.event.position.x, event.bounds);
            dragged.update(cx, |slider, _| slider.pointer_at(at, true));
            this.set_transparency(value_at(at), window, cx);
        },
    ))
}
