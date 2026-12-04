//! `player/IconButton.tsx`: the player's round buttons. The body lifts on hover, a soft halo
//! fades in behind the icon (yellow while the button is on), and the icon grows, shrinks when
//! pressed, and for previous and next nudges sideways. Every value springs as Framer's do.

use gpui_kit::{
    div, prelude::*, px, AnyElement, App, BoxShadow, Entity, Hsla, IntoElement, MouseButton,
    ParentElement, Styled, Window,
};
use playhead_model::motion::buttons::{self, icon_button as value, IconMotion};
use playhead_model::motion::{Gesture, Pressable};

use super::icon::icon;
use super::icon_button::IconButton;
use super::motion;
use crate::theme;
use crate::window::no_drag;

/// Where the halo's gradient is centred: `circle at 50% 42%`.
const HALO_CENTER_Y: f32 = 0.42;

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
    let color = mix(
        mix(muted, theme::foreground(), at(value::LIT)),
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
        element = element.tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
        });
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
    let glow = mix(
        theme::white(1.0),
        gpui_kit::hsla(1.0 / 6.0, 1.0, 0.5, 1.0),
        tint,
    );
    let alpha = at(value::HALO_ALPHA) / 0.8;
    let disc = scaled * 0.56;
    div()
        .absolute()
        .left(px((size - scaled) / 2.0))
        .top(px((size - scaled) / 2.0))
        .size(px(scaled))
        .rounded_full()
        .overflow_hidden()
        .opacity(at(value::HALO_OPACITY).clamp(0.0, 1.0))
        .child(
            div()
                .absolute()
                .left(px((scaled - disc) / 2.0))
                .top(px(scaled * HALO_CENTER_Y - disc / 2.0))
                .size(px(disc))
                .rounded_full()
                .shadow(vec![BoxShadow::new(
                    px(0.0),
                    px(0.0),
                    Hsla { a: alpha, ..glow },
                )
                .blur_radius(px(scaled * 0.34))]),
        )
}

fn mix(from: Hsla, to: Hsla, amount: f32) -> Hsla {
    let (a, b) = (from.to_rgb(), to.to_rgb());
    let t = amount.clamp(0.0, 1.0);
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    gpui_kit::Rgba {
        r: lerp(a.r, b.r),
        g: lerp(a.g, b.g),
        b: lerp(a.b, b.b),
        a: lerp(a.a, b.a),
    }
    .into()
}
