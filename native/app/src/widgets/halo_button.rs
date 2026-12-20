//! The player's round buttons. On hover the icon turns ink and a round tint fades in behind it;
//! a button that is on turns brand yellow with a soft yellow halo. Nothing moves or scales: GPUI
//! cannot scale an element, and redrawing the icon at a new fractional size every frame looked
//! jagged.

use gpui_kit::{
    canvas, div, prelude::*, px, AnyElement, App, Entity, IntoElement, MouseButton, ParentElement,
    Styled, Window,
};
use playhead_model::motion::buttons::{self, icon_button as value, IconMotion};
use playhead_model::motion::{Gesture, Pressable};

use super::icon::icon;
use super::icon_button::IconButton;
use super::motion;
use super::tooltip::{self, Side};
use crate::theme;
use crate::window::no_drag;

const DISABLED_OPACITY: f32 = 0.4;
const ACTIVE_HALO_ALPHA: f32 = 0.10;

pub fn render(
    button: IconButton,
    kind: IconMotion,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let active = button.active;
    let disabled = button.disabled;
    let state = window.use_keyed_state(button.id.clone(), cx, |_, _| buttons::icon_button(active));
    let now = motion::now();
    let reduced = motion::reduced(cx);
    state.update(cx, |press, _| {
        if disabled {
            press.hovered = false;
            press.pressed = false;
        }
        let gesture = if disabled {
            Gesture::of(active, false, false)
        } else {
            Gesture::of(active, press.hovered, press.pressed)
        };
        let pose = buttons::icon_button_pose(gesture, active, kind);
        press.pose(&pose, now, |index| reduced && value::moves(index));
    });
    let press = state.read(cx).clone();
    if press.is_animating(now) {
        window.request_animation_frame();
    }
    let at = |index| press.value(index, now) as f32;
    let size = button.size;
    let muted = button.color.unwrap_or_else(theme::muted);
    let on = at(value::ON).clamp(0.0, 1.0);
    let color = motion::mix(
        motion::mix(muted, theme::ink(), at(value::LIT)),
        theme::brand(),
        on,
    );
    let halo_bg = motion::mix(
        theme::hover_tint(),
        theme::alpha(theme::brand(), ACTIVE_HALO_ALPHA),
        on,
    );
    let tint = at(value::HALO_OPACITY).clamp(0.0, 1.0).max(on);
    let sync = state.clone();
    let mut element = no_drag(div().id(button.id))
        .relative()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .overflow_hidden()
        .when(disabled, |element| element.opacity(DISABLED_OPACITY))
        .child(
            // Clear stuck hover/press whenever the pointer is no longer over this button (e.g.
            // after an occluding menu opens/closes or a brief disabled-while-loading cycle).
            canvas(
                move |bounds, window, cx| {
                    if !bounds.contains(&window.mouse_position()) {
                        let stuck = sync.read(cx);
                        if stuck.hovered || stuck.pressed {
                            sync.update(cx, |press, _| {
                                press.hovered = false;
                                press.pressed = false;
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
        .child(
            div()
                .absolute()
                .size_full()
                .rounded_full()
                .bg(halo_bg)
                .opacity(tint),
        )
        .child(
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(icon(button.icon, button.icon_size, color)),
        );
    if !disabled {
        element = gestures(element, &state);
    }
    if let Some(tooltip) = button.tooltip {
        element = tooltip::tooltip(element, tooltip, (Side::Bottom, 8.0), false, window, cx);
    }
    if let Some(handler) = button.on_click.filter(|_| !disabled) {
        element = element.on_click(move |event, window, cx| {
            cx.stop_propagation();
            handler(event, window, cx);
        });
    }
    element.into_any_element()
}

/// Hover and press feed the button's `Pressable`, notifying only on actual state changes so
/// clicks elsewhere in the window (e.g. Settings) never invalidate `Player`.
pub(super) fn gestures(
    element: gpui_kit::Stateful<gpui_kit::Div>,
    state: &Entity<Pressable>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let set = |state: &Entity<Pressable>, f: fn(&mut Pressable) -> bool| {
        let state = state.clone();
        move |cx: &mut App| {
            state.update(cx, |press, cx| {
                if f(press) {
                    cx.notify();
                }
            })
        }
    };
    let (enter, leave) = (
        set(state, |p| {
            let changed = !p.hovered;
            p.hovered = true;
            changed
        }),
        set(state, |p| {
            let changed = p.hovered;
            p.hovered = false;
            changed
        }),
    );
    let down = set(state, |p| {
        let changed = !p.pressed;
        p.pressed = true;
        changed
    });
    let up = set(state, |p| {
        if !p.pressed {
            return false;
        }
        p.pressed = false;
        p.hovered = true;
        true
    });
    let up_out = set(state, |p| {
        if !p.pressed && !p.hovered {
            return false;
        }
        p.pressed = false;
        p.hovered = false;
        true
    });
    element
        .on_hover(move |hovered, _, cx| if *hovered { enter(cx) } else { leave(cx) })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| down(cx))
        // `on_click` stops propagation in the bubble phase before bubble-phase `on_mouse_up`
        // runs; clear `pressed` in capture so the button returns to hover after a click.
        .capture_any_mouse_up(move |event, _, cx| {
            if event.button == MouseButton::Left {
                up(cx);
            }
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| up_out(cx))
}
