//! `player/IconButton.tsx`: the player's round buttons. The body lifts on hover, a soft halo
//! fades in behind the icon (yellow while the button is on), and the icon grows, shrinks when
//! pressed, and for previous and next nudges sideways. Every value springs as Framer's do.

use gpui_kit::{
    div, prelude::*, px, AnyElement, App, Entity, Hsla, IntoElement, MouseButton, ParentElement,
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

/// Where the halo's gradient is centred: `circle at 50% 42%`.
const HALO_CENTER_Y: f32 = 0.42;
/// Its 100%: the farthest corner from the centre, as a fraction of the button.
const HALO_REACH: f32 = 0.7658;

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
    let muted = button.color.unwrap_or_else(theme::text_secondary);
    let color = motion::mix(
        motion::mix(muted, theme::foreground(), at(value::LIT)),
        theme::primary(),
        at(value::ON),
    );
    let icon_size = button.icon_size * at(value::ICON_SCALE);
    let mut element = no_drag(div().id(button.id))
        .relative()
        .top(px(at(value::BODY_Y)))
        .flex_none()
        .size(px(size))
        .rounded_full()
        .overflow_hidden()
        .when(disabled, |element| element.opacity(0.4))
        .child(halo(size, &press, now))
        .child(
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .relative()
                        .left(px(at(value::ICON_X)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(button.icon_size))
                        .child(icon(button.icon, icon_size, color)),
                ),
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

/// Hover and press feed the button's `Pressable`.
fn gestures(
    element: gpui_kit::Stateful<gpui_kit::Div>,
    state: &Entity<Pressable>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let set = |state: &Entity<Pressable>, f: fn(&mut Pressable)| {
        let state = state.clone();
        move |cx: &mut App| {
            state.update(cx, |press, cx| {
                f(press);
                cx.notify();
            })
        }
    };
    let (enter, leave) = (
        set(state, |p| p.hovered = true),
        set(state, |p| p.hovered = false),
    );
    let down = set(state, |p| p.pressed = true);
    let (up, up_out) = (
        set(state, |p| p.pressed = false),
        set(state, |p| p.pressed = false),
    );
    element
        .on_hover(move |hovered, _, cx| if *hovered { enter(cx) } else { leave(cx) })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| down(cx))
        .on_mouse_up(MouseButton::Left, move |_, _, cx| up(cx))
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| up_out(cx))
}

/// `haloVariants`: a radial glow. GPUI has no radial gradients, so the glow is a blurred
/// shadow of a disc at the gradient's centre, clipped to the halo's circle.
fn halo(size: f32, press: &Pressable, now: f64) -> impl IntoElement {
    let at = |index| press.value(index, now) as f32;
    let scaled = size * at(value::HALO_SCALE);
    let tint = at(value::HALO_TINT);
    let glow = motion::mix(
        theme::white(1.0),
        gpui_kit::hsla(1.0 / 6.0, 1.0, 0.5, 1.0),
        tint,
    );
    let rings = gradient_rings(at(value::HALO_ALPHA), tint).map(|(radius, centre_y, alpha)| {
        let (radius, centre_y) = (radius * scaled, centre_y * scaled);
        div()
            .absolute()
            .left(px(scaled / 2.0 - radius))
            .top(px(centre_y - radius))
            .size(px(radius * 2.0))
            .rounded_full()
            .bg(Hsla { a: alpha, ..glow })
    });
    div()
        .absolute()
        .left(px((size - scaled) / 2.0))
        .top(px((size - scaled) / 2.0))
        .size(px(scaled))
        .opacity(at(value::HALO_OPACITY).clamp(0.0, 1.0))
        .children(rings)
}

const RINGS: usize = 12;

/// `radial-gradient(circle at 50% 42%, a, a/4 58%, outer 75%)` inside the round button, as
/// nested discs: each ring's radius and centre (as fractions of the button) and the alpha
/// that, laid over the larger rings, gives the gradient's value at that radius. The centres
/// slide from 42% to the middle as the rings grow, so every ring stays inside the circle
/// (GPUI clips to rectangles, not to rounded corners).
fn gradient_rings(centre: f32, tint: f32) -> [(f32, f32, f32); RINGS] {
    let reach = HALO_REACH;
    let outer = 0.1 * centre * tint;
    let value = |radius: f32| {
        let at = radius / reach;
        if at <= 0.58 {
            centre + (centre / 4.0 - centre) * at / 0.58
        } else {
            let t = ((at - 0.58) / 0.17).min(1.0);
            centre / 4.0 + (outer - centre / 4.0) * t
        }
    };
    let mut rings = [(0.0, 0.0, 0.0); RINGS];
    let mut below = 0.0;
    for (index, ring) in rings.iter_mut().enumerate() {
        let radius = 0.5 * (RINGS - index) as f32 / RINGS as f32;
        let target = value(radius).clamp(0.0, 0.99);
        // Over `below`, a ring of alpha `a` gives 1 - (1 - below)(1 - a).
        let alpha = (1.0 - (1.0 - target) / (1.0 - below)).max(0.0);
        below = 1.0 - (1.0 - below) * (1.0 - alpha);
        *ring = (
            radius,
            HALO_CENTER_Y + 2.0 * (0.5 - HALO_CENTER_Y) * radius,
            alpha,
        );
    }
    rings
}
