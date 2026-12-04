//! Framer Motion in GPUI. Transitions come from `playhead_model::motion`, which resolves springs
//! and eases the way Framer does; this turns them into GPUI animations (for elements that enter
//! with `with_animation`) and gives retargetable values (`Animated`) a shared clock.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gpui_kit::Animation;
use playhead_model::motion::{CubicBezier, Transition};

/// Seconds since the app started: the clock every `Animated` value runs on.
pub fn now() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// A GPUI animation that follows `transition` from 0 to 1 (springs may overshoot).
pub fn animation(transition: Transition) -> Animation {
    let length = transition.length(0.0);
    Animation::new(Duration::from_secs_f64(length.max(0.001)))
        .with_easing(move |t| transition.progress(f64::from(t) * length, 0.0) as f32)
}

/// `{ type: "spring", stiffness, damping, mass }`.
pub fn spring(stiffness: f64, damping: f64, mass: f64) -> Animation {
    animation(Transition::physics(stiffness, damping, mass))
}

/// `{ duration, ease: [0.22, 1, 0.36, 1] }`, the renderer's fade.
pub fn fade(millis: u64) -> Animation {
    animation(Transition::tween(
        millis as f64 / 1000.0,
        CubicBezier(0.22, 1.0, 0.36, 1.0),
    ))
}
