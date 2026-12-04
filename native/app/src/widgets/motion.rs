//! Framer Motion in GPUI. Transitions come from `playhead_model::motion`, which resolves springs
//! and eases the way Framer does; this turns them into GPUI animations (for elements that enter
//! with `with_animation`) and gives retargetable values (`Animated`) a shared clock.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gpui_kit::Animation;
use playhead_model::motion::Transition;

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

/// The app's Reduce motion setting. Framer's `MotionConfig reducedMotion="always"` makes
/// positions, sizes and transforms instant while opacity and colour still animate.
#[derive(Default)]
struct ReduceMotion(bool);

impl gpui_kit::Global for ReduceMotion {}

pub fn set_reduced(reduced: bool, cx: &mut gpui_kit::App) {
    cx.set_global(ReduceMotion(reduced));
}

pub fn reduced(cx: &gpui_kit::App) -> bool {
    cx.try_global::<ReduceMotion>()
        .is_some_and(|reduce| reduce.0)
}

/// A movement's animation: instant when Reduce motion is on.
pub fn movement(transition: Transition, cx: &gpui_kit::App) -> Animation {
    if reduced(cx) {
        Animation::new(Duration::from_millis(1))
    } else {
        animation(transition)
    }
}

/// `animation`, started `delay` seconds late (Framer's `delay` and `delayChildren`).
pub fn delayed(transition: Transition, delay: f64) -> Animation {
    let length = transition.length(0.0);
    let total = (delay + length).max(0.001);
    Animation::new(Duration::from_secs_f64(total)).with_easing(move |t| {
        let elapsed = f64::from(t) * total - delay;
        if elapsed <= 0.0 {
            0.0
        } else {
            transition.progress(elapsed, 0.0) as f32
        }
    })
}

/// `movement`, started `delay` seconds late.
pub fn movement_delayed(transition: Transition, delay: f64, cx: &gpui_kit::App) -> Animation {
    if reduced(cx) {
        Animation::new(Duration::from_millis(1))
    } else {
        delayed(transition, delay)
    }
}

/// `from` blended toward `to` in RGB, as CSS and Framer interpolate colours.
pub fn mix(from: gpui_kit::Hsla, to: gpui_kit::Hsla, amount: f32) -> gpui_kit::Hsla {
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
