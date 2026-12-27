//! The 48 px ink play button (`Player.tsx`): it is ringed and slightly larger under the pointer,
//! goes back to its own size when pressed, and its triangle folds into the pause bars. macOS
//! switches hover states at once to avoid full-window redraws (#119). Windows fades just
//! the ring to keep the edge smooth at fractional scales (#124).

use gpui_kit::{
    canvas, div, point, prelude::*, px, App, BoxShadow, ElementId, IntoElement, MouseButton,
    ParentElement, PathBuilder, Styled, Window,
};
use playhead_model::motion::buttons::{self, PlayPose};
use playhead_model::motion::{Animated, Gesture};

use crate::theme;
use crate::widgets::motion;

const SIZE: f32 = 48.0;
const ICON: f32 = 24.0;
/// The hover ring's width and alpha.
const RING: f32 = 1.0;
const RING_ALPHA: f32 = 0.46;
/// Paused, the triangle sits 1 px right of centre (`translate-x-px`).
const NUDGE: f32 = 1.0;
const DISABLED_OPACITY: f32 = 0.5;

struct PlayState {
    hovered: bool,
    pressed: bool,
    /// 0 play, 1 pause.
    morph: Animated,
    ring: Animated,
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
            hovered: false,
            pressed: false,
            ring: Animated::new(0.0, playhead_model::motion::Transition::duration(0.1)),
            morph: Animated::new(f64::from(u8::from(playing)), buttons::morph()),
        }
    });
    let now = motion::now();
    let reduced = motion::reduced(cx);
    state.update(cx, |state, _| {
        if !enabled {
            state.hovered = false;
            state.pressed = false;
        }
        let target = f64::from(u8::from(playing));
        if reduced || !window.is_visible() {
            state.morph.set(target);
        } else {
            state.morph.animate_to(target, now);
        }
        let pose = buttons::play_button_pose(Gesture::of(false, state.hovered, state.pressed));
        let ring = f64::from(u8::from(pose.ring));
        if cfg!(target_os = "windows") && enabled && !reduced && window.is_visible() {
            state.ring.animate_to(ring, now);
        } else {
            state.ring.set(ring);
        }
    });
    let read = state.read(cx);
    if !read.morph.is_done(now) || !read.ring.is_done(now) {
        window.request_animation_frame();
    }
    let pose = buttons::play_button_pose(Gesture::of(false, read.hovered, read.pressed));
    let morph = read.morph.value(now);
    let label = if playing { "Pause" } else { "Play" };
    let sync = state.clone();
    let mut button = div()
        .id("play")
        .relative()
        .flex_none()
        .size(px(SIZE))
        .when(!enabled, |button| button.opacity(DISABLED_OPACITY))
        .child(
            canvas(
                move |bounds, window, cx| {
                    if !bounds.contains(&window.mouse_position()) {
                        let stuck = sync.read(cx);
                        if stuck.hovered || stuck.pressed {
                            sync.update(cx, |state, _| {
                                state.hovered = false;
                                state.pressed = false;
                            });
                            window.request_animation_frame();
                        }
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .child(disc(pose, read.ring.value(now) as f32))
        .child(icon(morph, !playing))
        .map(|button| crate::widgets::tooltip::component_tooltip(button, label));
    if enabled {
        let set = |f: fn(&mut PlayState) -> bool| {
            let state = state.clone();
            move |cx: &mut App| {
                state.update(cx, |state, cx| {
                    if f(state) {
                        cx.notify();
                    }
                })
            }
        };
        let enter = set(|s| !std::mem::replace(&mut s.hovered, true));
        let leave = set(|s| std::mem::replace(&mut s.hovered, false));
        let down = set(|s| !std::mem::replace(&mut s.pressed, true));
        let up = set(|s| {
            let was = std::mem::replace(&mut s.pressed, false);
            s.hovered |= was;
            was
        });
        let up_out = set(|s| {
            let was = s.pressed || s.hovered;
            s.pressed = false;
            s.hovered = false;
            was
        });
        button = button
            .on_hover(move |hovered, _, cx| if *hovered { enter(cx) } else { leave(cx) })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| down(cx))
            // `on_click` stops propagation in the bubble phase, which runs before a bubble-phase
            // `on_mouse_up` on the same element; clear `pressed` in capture so the button goes
            // back to its hover size instead of staying stuck in its pressed pose.
            .capture_any_mouse_up(move |event, _, cx| {
                if event.button == MouseButton::Left {
                    up(cx);
                }
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| up_out(cx))
            .on_click(move |event, window, cx| {
                cx.stop_propagation();
                on_click(event, window, cx);
            });
    }
    button
}

/// The ink circle with its hover ring.
fn disc(pose: PlayPose, ring: f32) -> impl IntoElement {
    // On Windows one fading outer edge replaces the separately rounded growth and
    // border. They used to land on different frames at fractional scales (#124).
    let diameter = if cfg!(target_os = "windows") {
        SIZE
    } else {
        pose.diameter
    };
    let inset = (SIZE - diameter) / 2.0;
    div()
        .absolute()
        .left(px(inset))
        .top(px(inset))
        .size(px(diameter))
        .rounded_full()
        .bg(theme::ink())
        .when(ring > 0.0, |disc| {
            let color = theme::alpha(theme::ink(), RING_ALPHA * ring);
            disc.shadow(vec![
                BoxShadow::new(px(0.0), px(0.0), color).spread_radius(px(RING))
            ])
        })
}

/// The 24 px icon, a little smaller as the pause bars.
fn icon(morph: f64, nudge: bool) -> impl IntoElement {
    let size = ICON * buttons::play_icon_scale(morph) as f32;
    div()
        .absolute()
        .left(px((SIZE - ICON) / 2.0 + if nudge { NUDGE } else { 0.0 }))
        .top(px((SIZE - ICON) / 2.0))
        .size(px(ICON))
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
                            window.paint_path(path, theme::on_ink());
                        }
                    }
                },
            )
            .size_full(),
        )
}
