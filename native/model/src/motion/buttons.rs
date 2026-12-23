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

/// The play button's values.
pub mod play_button {
    pub const SCALE: usize = 0;
    pub const Y: usize = 1;
    /// 0 none, 1 the hover shadow and ring.
    pub const SHADOW: usize = 2;
    pub const ICON_SCALE: usize = 3;
    pub fn moves(index: usize) -> bool {
        matches!(index, SCALE | Y | ICON_SCALE)
    }
}

/// Short, and ending on time: every frame of it redraws the window.
fn play() -> Transition {
    Transition::moderate()
}

/// The button's drawn sizes at 48 px: whole pixels, so its edge is crisp once it stops.
const HOVER_SCALE: f64 = 52.0 / 48.0;
const TAP_SCALE: f64 = 44.0 / 48.0;

pub fn play_button(playing: bool) -> Pressable {
    let mut press = Pressable::new([(1.0, play()), (0.0, play()), (0.0, play()), (1.0, play())]);
    press.pose(
        &play_button_pose(Gesture::Rest, false, playing),
        0.0,
        |_| true,
    );
    press
}

/// `whileHover` / `whileTap` on the button, and the icon's own `animate` and `whileHover`
/// (which follows the pointer over the 24 px icon, not the whole button).
pub fn play_button_pose(gesture: Gesture, icon_hovered: bool, playing: bool) -> [Target; 4] {
    use Target::{Keep, To};
    let icon = To(if icon_hovered {
        1.09
    } else if playing {
        0.96
    } else {
        1.0
    });
    match gesture {
        Gesture::Rest | Gesture::Active => [To(1.0), To(0.0), To(0.0), icon],
        Gesture::Hover => [To(HOVER_SCALE), To(-2.0), To(1.0), icon],
        // `whileTap` sets no shadow, so hover's stays.
        Gesture::Tap => [To(TAP_SCALE), To(0.0), Keep, icon],
    }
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
    fn play_button_hover_is_short_and_lands_on_whole_pixels() {
        let mut press = play_button(false);
        press.pose(&play_button_pose(Gesture::Hover, true, false), 1.0, |_| false);
        assert!(press.is_animating(1.1));
        assert!(!press.is_animating(1.17));
        assert_eq!(press.value(play_button::SCALE, 1.17) * 48.0, 52.0);
    }

    #[test]
    fn morph_ends_on_the_pause_bars() {
        assert_eq!(play_pause(0.0), PLAY);
        assert_eq!(play_pause(1.0), PAUSE);
    }

    #[test]
    fn playing_shrinks_the_icon() {
        let press = play_button(true);
        assert_eq!(press.value(play_button::ICON_SCALE, 0.0), 0.96);
    }
}
