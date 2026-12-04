//! Framer Motion's enter transitions as GPUI animations: springs sampled into easings
//! (`sampled_easing`), and the short ease-out fades the dialogs use.

use std::time::Duration;

use gpui_kit::{ease_out_quint, sampled_easing, Animation, SpringConfig};

/// How close a sampled spring must get to rest before it counts as settled.
const SPRING_EPSILON: f32 = 0.001;

/// `{ type: "spring", stiffness, damping, mass }`, as a 0–1 progress that may overshoot.
pub fn spring(stiffness: f32, damping: f32, mass: f32) -> Animation {
    let (duration, easing) =
        sampled_easing(SpringConfig::new(stiffness, damping, mass), SPRING_EPSILON);
    Animation::new(duration).with_easing(easing)
}

/// `{ duration, ease: [0.22, 1, 0.36, 1] }`, close to an ease-out quint.
pub fn fade(millis: u64) -> Animation {
    Animation::new(Duration::from_millis(millis)).with_easing(ease_out_quint())
}
