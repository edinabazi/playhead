//! A number that eases to wherever a view asks it to be: a switch's knob, a segmented
//! control's pill. Keyed by element so it survives renders; instant under Reduce motion.

use gpui_kit::{App, ElementId, Window};
use playhead_model::motion::{Animated, Transition};

use super::motion;

/// Where the value keyed `id` is now on its way to `target`, and asks for frames until it
/// arrives. The first render starts it at `target`.
pub fn glide(
    id: impl Into<ElementId>,
    target: f64,
    transition: Transition,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let state = window.use_keyed_state(id.into(), cx, |_, _| Animated::new(target, transition));
    let (now, reduced) = (motion::now(), motion::reduced(cx));
    let (value, moving) = state.update(cx, |value, _| {
        if reduced {
            value.set(target);
        } else if value.target() != target {
            value.animate_with(target, now, transition);
        }
        (value.value(now), !value.is_done(now))
    });
    if moving {
        window.request_animation_frame();
    }
    value as f32
}
