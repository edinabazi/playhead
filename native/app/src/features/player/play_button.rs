//! The 48 px white play button (`Player.tsx`): it grows, lifts and casts a glow on hover, sinks
//! when pressed, and its triangle folds into the pause bars. GPUI cannot scale an element, so
//! the circle is redrawn at the scaled size around its centre, and the icon is two polygons.

use gpui_kit::{
    canvas, div, point, prelude::*, px, App, BoxShadow, ElementId, Entity, Hsla, IntoElement,
    MouseButton, ParentElement, PathBuilder, Styled, Window,
};
use playhead_model::motion::buttons::{self, play_button as value};
use playhead_model::motion::{Animated, Gesture, Pressable};

use crate::widgets::motion;

const SIZE: f32 = 48.0;
const ICON: f32 = 24.0;

struct PlayState {
    press: Pressable,
    /// 0 play, 1 pause.
    morph: Animated,
    icon_hovered: bool,
}

pub fn play_button(
    playing: bool,
    enabled: bool,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let state = window.use_keyed_state(ElementId::Name("play-button".into()), cx, |_, _| {
        PlayState {
            press: buttons::play_button(playing),
            morph: Animated::new(f64::from(u8::from(playing)), buttons::morph()),
            icon_hovered: false,
        }
    });
    let now = motion::now();
    let reduced = motion::reduced(cx);
    state.update(cx, |state, _| {
        let press = &state.press;
        let gesture = if enabled {
            Gesture::of(false, press.hovered, press.pressed)
        } else {
            Gesture::Rest
        };
        let pose = buttons::play_button_pose(gesture, enabled && state.icon_hovered, playing);
        state
            .press
            .pose(&pose, now, |index| reduced && value::moves(index));
        state.morph.animate_to(f64::from(u8::from(playing)), now);
    });
    let read = state.read(cx);
    if read.press.is_animating(now) || !read.morph.is_done(now) {
        window.request_animation_frame();
    }
    let at = |index| read.press.value(index, now) as f32;
    let (scale, shadow) = (at(value::SCALE), at(value::SHADOW).clamp(0.0, 1.0));
    let icon_scale = at(value::ICON_SCALE);
    let morph = read.morph.value(now);
    let diameter = SIZE * scale;
    let label = if playing { "Pause" } else { "Play" };
    let mut button = div()
        .id("play")
        .relative()
        .top(px(at(value::Y)))
        .flex_none()
        .size(px(SIZE))
        .when(!enabled, |button| button.opacity(0.5))
        .child(
            div()
                .absolute()
                .left(px((SIZE - diameter) / 2.0))
                .top(px((SIZE - diameter) / 2.0))
                .size(px(diameter))
                .rounded_full()
                .bg(gpui_kit::white())
                .shadow(glow(shadow, scale)),
        )
        .child(icon(&state, morph, icon_scale, !playing, enabled))
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(label).build(window, cx)
        });
    if enabled {
        let set = |f: fn(&mut PlayState)| {
            let state = state.clone();
            move |cx: &mut App| {
                state.update(cx, |state, cx| {
                    f(state);
                    cx.notify();
                })
            }
        };
        let (enter, leave) = (
            set(|s| s.press.hovered = true),
            set(|s| s.press.hovered = false),
        );
        let (down, up) = (
            set(|s| s.press.pressed = true),
            set(|s| s.press.pressed = false),
        );
        let up_out = set(|s| s.press.pressed = false);
        button = button
            .on_hover(move |hovered, _, cx| if *hovered { enter(cx) } else { leave(cx) })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| down(cx))
            .on_mouse_up(MouseButton::Left, move |_, _, cx| up(cx))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| up_out(cx))
            .on_click(move |event, window, cx| {
                cx.stop_propagation();
                on_click(event, window, cx);
            });
    }
    button
}

/// `0 14px 34px rgba(255,255,255,0.14), 0 0 0 1px rgba(255,255,255,0.46)`, faded in by
/// `amount` and scaled with the button.
fn glow(amount: f32, scale: f32) -> Vec<BoxShadow> {
    if amount <= 0.0 {
        return Vec::new();
    }
    let white = |alpha: f32| Hsla {
        a: alpha * amount,
        ..gpui_kit::white()
    };
    vec![
        BoxShadow::new(px(0.0), px(14.0 * scale * amount), white(0.14))
            .blur_radius(px(34.0 * scale * amount)),
        BoxShadow::new(px(0.0), px(0.0), white(0.46)).spread_radius(px(scale * amount)),
    ]
}

/// The 24 px icon, which grows on its own hover. Paused, it sits 1 px right (`translate-x-px`).
fn icon(
    state: &Entity<PlayState>,
    morph: f64,
    scale: f32,
    nudge: bool,
    enabled: bool,
) -> impl IntoElement {
    let size = ICON * scale;
    let hover = state.clone();
    div()
        .id("play-icon")
        .absolute()
        .left(px((SIZE - ICON) / 2.0 + if nudge { 1.0 } else { 0.0 }))
        .top(px((SIZE - ICON) / 2.0))
        .size(px(ICON))
        .when(enabled, |icon| {
            icon.on_hover(move |hovered, _, cx| {
                hover.update(cx, |state, cx| {
                    state.icon_hovered = *hovered;
                    cx.notify();
                })
            })
        })
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let offset = (ICON - size) / 2.0;
                    let unit = size / 24.0;
                    let origin = bounds.origin;
                    for polygon in buttons::play_pause(morph) {
                        let mut path = PathBuilder::fill();
                        for (index, (x, y)) in polygon.into_iter().enumerate() {
                            let at = point(
                                origin.x + px(offset + x as f32 * unit),
                                origin.y + px(offset + y as f32 * unit),
                            );
                            if index == 0 {
                                path.move_to(at);
                            } else {
                                path.line_to(at);
                            }
                        }
                        path.close();
                        if let Ok(path) = path.build() {
                            window.paint_path(path, gpui_kit::black());
                        }
                    }
                },
            )
            .size_full(),
        )
}
