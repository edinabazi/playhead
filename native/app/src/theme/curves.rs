//! The design system's motion: a duration and a curve per kind of move. Most moves finish under
//! a third of a second; a highlight is one shape that travels.

use playhead_model::motion::{CubicBezier, Transition};

/// Hover, colour, small fades, pressed (scale 0.97).
pub fn quick() -> Transition {
    Transition::tween(0.14, CubicBezier(0.2, 0.8, 0.2, 1.0))
}

/// A switch, a selection landing, a menu opening: lands without overshoot.
pub fn settle() -> Transition {
    Transition::tween(0.32, CubicBezier(0.25, 1.0, 0.35, 1.0))
}

/// A highlight travelling between rows, segments or menu items: the faintest overshoot.
pub fn glide() -> Transition {
    Transition::tween(0.36, CubicBezier(0.3, 1.08, 0.4, 1.0))
}

/// One view giving way to another: a settings pane, the player's title on a track change.
pub fn smooth() -> Transition {
    Transition::tween(0.42, CubicBezier(0.25, 0.8, 0.25, 1.0))
}

/// Arriving: the floating player, a page's first paint.
pub fn rise() -> Transition {
    Transition::tween(0.6, CubicBezier(0.16, 1.0, 0.3, 1.0))
}

/// A waveform sweeping in over its placeholder, left to right.
pub fn sweep() -> Transition {
    Transition::tween(0.8, CubicBezier(0.45, 0.0, 0.2, 1.0))
}

/// Between one arriving thing and the next, in seconds.
pub const STAGGER: f64 = 0.06;
/// How long the new view waits in a swap, in seconds, so the old one has begun to fade.
pub const SWAP_DELAY: f64 = 0.1;
/// How far a swapped-in view rises, in px, and the blur it sharpens from.
pub const SWAP_RISE: f32 = 10.0;
pub const SWAP_BLUR: f32 = 4.0;
/// A pressed control's scale.
pub const PRESS_SCALE: f32 = 0.97;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_end_where_they_should() {
        for transition in [quick(), settle(), glide(), smooth(), rise(), sweep()] {
            let length = transition.length(0.0);
            assert!((transition.progress(length, 0.0) - 1.0).abs() < 1e-6);
        }
        assert!((glide().length(0.0) - 0.36).abs() < 1e-9);
    }
}
