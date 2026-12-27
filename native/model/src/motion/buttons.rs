//! The player's buttons: `player/IconButton.tsx` and the play button in `Player.tsx`.
//!
//! Every value here is drawn. A value that animates without being drawn still keeps the whole
//! window redrawing at the display's rate until it settles (#119).

use super::press::{Gesture, Pressable, Target};
use super::{CubicBezier, Transition};

/// Tailwind's `transition-colors duration-150`.
fn colors() -> Transition {
    Transition::tween(0.15, CubicBezier(0.4, 0.0, 0.2, 1.0))
}

/// The icon button's one animated value. Hover and press are not among them: they switch at once,
/// like every other button in the app, so sweeping the pointer over a row of buttons costs one
/// redraw each instead of a burst.
pub mod icon_button {
    /// 0 off, 1 the active yellow (`text-primary`).
    pub const ON: usize = 0;
}

pub fn icon_button(active: bool) -> Pressable {
    Pressable::new([(f64::from(active), colors())])
}

pub fn icon_button_pose(active: bool) -> [Target; 1] {
    [Target::To(f64::from(active))]
}

/// How strongly an icon button's round tint shows for `gesture`.
pub fn icon_button_tint(gesture: Gesture) -> f32 {
    match gesture {
        Gesture::Rest | Gesture::Active => 0.0,
        Gesture::Hover => 1.0,
        Gesture::Tap => 0.8,
    }
}

/// How the play button is drawn, in pixels. Whole ones, so its edge is crisp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayPose {
    pub diameter: f32,
    pub ring: bool,
}

/// `whileHover` / `whileTap` on the button. It switches between these at once: easing between
/// them took a burst of whole-window redraws for each hover. Without the easing a big change looks
/// like a jump, so its edge moves 1 px at most and it stays in place.
pub fn play_button_pose(gesture: Gesture) -> PlayPose {
    let (diameter, ring) = match gesture {
        Gesture::Rest | Gesture::Active => (48.0, false),
        Gesture::Hover => (50.0, true),
        Gesture::Tap => (48.0, true),
    };
    PlayPose { diameter, ring }
}

/// The icon's size, from the triangle (0) to the slightly smaller pause bars (1).
pub fn play_icon_scale(morph: f64) -> f64 {
    1.0 - 0.04 * morph
}

/// `PlayPauseMorphIcon`'s `d` transition.
pub fn morph() -> Transition {
    Transition::tween(0.18, CubicBezier(0.22, 1.0, 0.36, 1.0))
}

const PLAY: [[(f64, f64); 4]; 2] = [
    [(5.0, 5.0), (12.0, 8.7), (12.0, 15.3), (5.0, 19.0)],
    [(12.0, 8.7), (20.0, 12.0), (12.0, 15.3), (12.0, 8.7)],
];
const PAUSE: [[(f64, f64); 4]; 2] = [
    [(5.0, 4.0), (10.0, 4.0), (10.0, 20.0), (5.0, 20.0)],
    [(14.0, 4.0), (19.0, 4.0), (19.0, 20.0), (14.0, 20.0)],
];

/// The icon's two polygons in its 24-unit box, from play (0) to the pause bars (1), point by
/// point as Framer interpolates the paths.
pub fn play_pause(t: f64) -> [[(f64, f64); 4]; 2] {
    let mut shape = PLAY;
    for (polygon, pause) in shape.iter_mut().zip(PAUSE) {
        for (point, to) in polygon.iter_mut().zip(pause) {
            point.0 += (to.0 - point.0) * t;
            point.1 += (to.1 - point.1) * t;
        }
    }
    shape
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweeping_over_an_icon_button_never_animates() {
        let mut press = icon_button(false);
        for gesture in [Gesture::Hover, Gesture::Tap, Gesture::Hover, Gesture::Rest] {
            press.hovered = gesture != Gesture::Rest;
            press.pressed = gesture == Gesture::Tap;
            press.pose(&icon_button_pose(false), 1.0, |_| false);
            assert!(!press.is_animating(1.0));
        }
        press.pose(&icon_button_pose(true), 2.0, |_| false);
        assert!(press.is_animating(2.1));
        assert!(!press.is_animating(2.16));
        assert_eq!(press.value(icon_button::ON, 2.16), 1.0);
    }

    #[test]
    fn the_play_buttons_edge_moves_one_whole_pixel_at_most() {
        for gesture in [Gesture::Rest, Gesture::Hover, Gesture::Tap] {
            let inset = (48.0 - play_button_pose(gesture).diameter) / 2.0;
            assert_eq!(inset.fract(), 0.0, "{gesture:?}");
            assert!(inset.abs() <= 1.0, "{gesture:?}");
        }
    }

    #[test]
    fn morph_ends_on_the_pause_bars() {
        assert_eq!(play_pause(0.0), PLAY);
        assert_eq!(play_pause(1.0), PAUSE);
    }

    #[test]
    fn playing_shrinks_the_icon() {
        assert_eq!(play_icon_scale(0.0), 1.0);
        assert_eq!(play_icon_scale(1.0), 0.96);
    }
}
