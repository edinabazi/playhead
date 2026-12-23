//! The 48 px ink play button (`Player.tsx`): it grows, lifts and casts a glow on hover, sinks
//! when pressed, and its triangle folds into the pause bars. GPUI cannot scale an element, so
//! the circle is redrawn at the scaled size around its centre, and the icon is two polygons.
//!
//! GPUI rounds every box to whole pixels. At 100% display scale that turned the 4 px of growth
//! into a few visible jumps, however many frames were drawn (#124), so the circle is a path,
//! which keeps its fractions, while it moves, and a box again once it stops on whole pixels.

use gpui_kit::{
    canvas, div, point, prelude::*, px, App, Bounds, BoxShadow, ElementId, Entity, Hsla,
    IntoElement, MouseButton, ParentElement, PathBuilder, Pixels, Styled, Window,
};
use playhead_model::motion::buttons::{self, play_button as value};
use playhead_model::motion::{Animated, Gesture, Pressable};

use crate::theme;
use crate::widgets::motion;

const SIZE: f32 = 48.0;
const ICON: f32 = 24.0;
/// The hover glow: drop and blur at full lift, and the alphas of the glow and the ring.
const GLOW_Y: f32 = 14.0;
const GLOW_BLUR: f32 = 34.0;
const GLOW_ALPHA: f32 = 0.14;
const RING_ALPHA: f32 = 0.46;
/// The ring's width.
const RING: f32 = 1.0;
/// Paused, the triangle sits 1 px right of centre (`translate-x-px`).
const NUDGE: f32 = 1.0;
const DISABLED_OPACITY: f32 = 0.5;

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
        if !enabled {
            state.press.hovered = false;
            state.press.pressed = false;
            state.icon_hovered = false;
        }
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
    let moving = read.press.is_animating(now);
    if moving || !read.morph.is_done(now) {
        window.request_animation_frame();
    }
    let at = |index| read.press.value(index, now) as f32;
    let (scale, y, shadow) = (
        at(value::SCALE),
        at(value::Y),
        at(value::SHADOW).clamp(0.0, 1.0),
    );
    let icon_scale = at(value::ICON_SCALE);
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
                        if stuck.press.hovered || stuck.press.pressed || stuck.icon_hovered {
                            sync.update(cx, |state, _| {
                                state.press.hovered = false;
                                state.press.pressed = false;
                                state.icon_hovered = false;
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
        .child(disc(scale, y, shadow, moving))
        .child(icon(&state, morph, icon_scale, y, !playing, enabled))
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
        let (enter, leave) = (
            set(|s| {
                let changed = !s.press.hovered;
                s.press.hovered = true;
                changed
            }),
            set(|s| {
                let mut changed = s.press.hovered;
                s.press.hovered = false;
                if !s.press.pressed && s.icon_hovered {
                    s.icon_hovered = false;
                    changed = true;
                }
                changed
            }),
        );
        let (down, up) = (
            set(|s| {
                let changed = !s.press.pressed;
                s.press.pressed = true;
                changed
            }),
            set(|s| {
                if !s.press.pressed {
                    return false;
                }
                s.press.pressed = false;
                s.press.hovered = true;
                true
            }),
        );
        let up_out = set(|s| {
            if !s.press.pressed && !s.press.hovered && !s.icon_hovered {
                return false;
            }
            s.press.pressed = false;
            s.press.hovered = false;
            s.icon_hovered = false;
            true
        });
        button = button
            .on_hover(move |hovered, _, cx| if *hovered { enter(cx) } else { leave(cx) })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| down(cx))
            // `on_click` stops propagation in the bubble phase, which runs before a bubble-phase
            // `on_mouse_up` on the same element; clear `pressed` in capture so the button springs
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

/// The ink circle with its hover glow and ring, `scale` times 48 px and lifted by `y`.
fn disc(scale: f32, y: f32, shadow: f32, moving: bool) -> impl IntoElement {
    let diameter = SIZE * scale;
    let inset = (SIZE - diameter) / 2.0;
    let mut shadows = Vec::new();
    if shadow > 0.0 {
        shadows.push(
            BoxShadow::new(px(0.0), px(GLOW_Y * scale * shadow), ring(GLOW_ALPHA * shadow))
                .blur_radius(px(GLOW_BLUR * scale * shadow)),
        );
        if !moving {
            shadows.push(
                BoxShadow::new(px(0.0), px(0.0), ring(RING_ALPHA * shadow))
                    .spread_radius(px(RING * scale * shadow)),
            );
        }
    }
    div()
        .absolute()
        .size(px(SIZE))
        .child(
            div()
                .absolute()
                .left(px(inset))
                .top(px(inset + y))
                .size(px(diameter))
                .rounded_full()
                .when(!moving, |disc| disc.bg(theme::ink()))
                .shadow(shadows),
        )
        .when(moving, |face| {
            face.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let radius = diameter / 2.0;
                        let ink = theme::ink();
                        if shadow > 0.0 {
                            let edge = radius + RING * scale * shadow;
                            paint_circle(bounds, y, edge, ring(RING_ALPHA * shadow), window);
                        }
                        paint_circle(bounds, y, radius, ink, window);
                    },
                )
                .absolute()
                .size_full(),
            )
        })
}

fn ring(alpha: f32) -> Hsla {
    theme::alpha(theme::ink(), alpha)
}

/// A circle on the centre of `bounds`, `y` lower, at its exact fractional place and size.
fn paint_circle(bounds: Bounds<Pixels>, y: f32, radius: f32, color: Hsla, window: &mut Window) {
    let centre = bounds.center();
    let (left, right) = (
        point(centre.x - px(radius), centre.y + px(y)),
        point(centre.x + px(radius), centre.y + px(y)),
    );
    let radii = point(px(radius), px(radius));
    let mut path = PathBuilder::fill();
    path.move_to(left);
    path.arc_to(radii, px(0.0), false, true, right);
    path.arc_to(radii, px(0.0), false, true, left);
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// The 24 px icon, which grows on its own hover.
fn icon(
    state: &Entity<PlayState>,
    morph: f64,
    scale: f32,
    y: f32,
    nudge: bool,
    enabled: bool,
) -> impl IntoElement {
    let size = ICON * scale;
    let hover = state.clone();
    div()
        .id("play-icon")
        .absolute()
        .left(px((SIZE - ICON) / 2.0 + if nudge { NUDGE } else { 0.0 }))
        .top(px((SIZE - ICON) / 2.0 + y))
        .size(px(ICON))
        .when(enabled, |icon| {
            icon.on_hover(move |hovered, _, cx| {
                hover.update(cx, |state, cx| {
                    if state.icon_hovered != *hovered {
                        state.icon_hovered = *hovered;
                        cx.notify();
                    }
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
                            window.paint_path(path, theme::on_ink());
                        }
                    }
                },
            )
            .size_full(),
        )
}
