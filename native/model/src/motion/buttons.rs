//! The player's buttons: `player/IconButton.tsx` (body, halo and icon variants) and the play
//! button in `Player.tsx`, as poses for `Pressable`.

use super::press::{Gesture, Pressable, Target};
use super::{CubicBezier, Transition};

/// `buttonTransition`: the body and the halo.
fn button() -> Transition {
    Transition::physics(520.0, 30.0, 0.62)
}

/// `iconTransition`, also the play button's icon.
fn icon() -> Transition {
    Transition::physics(680.0, 24.0, 0.5)
}

/// Tailwind's `transition-colors duration-150`.
fn colors() -> Transition {
    Transition::tween(0.15, CubicBezier(0.4, 0.0, 0.2, 1.0))
}

/// `motionType`: how the icon moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IconMotion {
    #[default]
    Default,
    Previous,
    Next,
    /// Shuffle and repeat: they shrink further when pressed.
    Shrink,
}

/// The icon button's values, in `Pressable` order.
pub mod icon_button {
    pub const BODY_Y: usize = 0;
    pub const HALO_OPACITY: usize = 1;
    pub const HALO_SCALE: usize = 2;
    /// The halo gradient's centre alpha.
    pub const HALO_ALPHA: usize = 3;
    /// 0 white, 1 the active yellow.
    pub const HALO_TINT: usize = 4;
    pub const ICON_SCALE: usize = 5;
    pub const ICON_X: usize = 6;
    /// 0 muted, 1 foreground (`hover:text-foreground`).
    pub const LIT: usize = 7;
    /// 0 muted, 1 primary (`text-primary`).
    pub const ON: usize = 8;
    /// The values that are positions or sizes, which Reduce motion makes instant.
    pub fn moves(index: usize) -> bool {
        matches!(index, BODY_Y | HALO_SCALE | ICON_SCALE | ICON_X)
    }
}

pub fn icon_button(active: bool) -> Pressable {
    let gesture = if active {
        Gesture::Active
    } else {
        Gesture::Rest
    };
    let mut press = Pressable::new([
        (0.0, button()),
        (0.0, button()),
        (0.95, button()),
        (0.12, button()),
        (0.0, button()),
        (1.0, icon()),
        (0.0, icon()),
        (0.0, colors()),
        (0.0, colors()),
    ]);
    press.pose(
        &icon_button_pose(gesture, active, IconMotion::Default),
        0.0,
        |_| true,
    );
    press
}

/// `buttonVariants`, `haloVariants` and `getIconVariants` for `gesture`, plus the CSS colour.
pub fn icon_button_pose(gesture: Gesture, active: bool, motion: IconMotion) -> [Target; 9] {
    use Target::{From, Keep, To};
    let side = match motion {
        IconMotion::Previous => -1.0,
        IconMotion::Next => 1.0,
        IconMotion::Default | IconMotion::Shrink => 0.0,
    };
    let pressed_scale = match motion {
        IconMotion::Default => 0.95,
        IconMotion::Previous | IconMotion::Next => 0.86,
        IconMotion::Shrink => 0.84,
    };
    let lit = To(if active {
        0.0
    } else {
        f64::from(gesture != Gesture::Rest && gesture != Gesture::Active)
    });
    let on = To(f64::from(active));
    match gesture {
        Gesture::Rest => [
            To(0.0),
            To(0.0),
            To(0.95),
            To(0.12),
            To(0.0),
            To(1.0),
            To(0.0),
            lit,
            on,
        ],
        Gesture::Active => [
            To(0.0),
            To(1.0),
            To(1.0),
            To(0.18),
            To(1.0),
            To(1.0),
            To(0.0),
            lit,
            on,
        ],
        Gesture::Hover => [
            To(-0.5),
            To(1.0),
            To(1.0),
            To(0.16),
            To(0.0),
            To(1.05),
            if side == 0.0 {
                To(0.0)
            } else {
                From(side, 2.0 * side)
            },
            lit,
            on,
        ],
        // `tap` sets no background, so the hover gradient stays while pressing.
        Gesture::Tap => [
            To(0.0),
            To(0.8),
            To(0.95),
            Keep,
            Keep,
            To(pressed_scale),
            To(3.0 * side),
            lit,
            on,
        ],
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

fn play() -> Transition {
    Transition::physics(620.0, 28.0, 0.58)
}

pub fn play_button(playing: bool) -> Pressable {
    let mut press = Pressable::new([(1.0, play()), (0.0, play()), (0.0, play()), (1.0, icon())]);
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
        Gesture::Hover => [To(1.07), To(-2.0), To(1.0), icon],
        // `whileTap` sets no shadow, so hover's stays.
        Gesture::Tap => [To(0.9), To(0.0), Keep, icon],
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
    fn previous_nudges_left_and_settles() {
        let mut press = icon_button(false);
        let pose = icon_button_pose(Gesture::Hover, false, IconMotion::Previous);
        press.pose(&pose, 1.0, |_| false);
        assert_eq!(press.value(icon_button::ICON_X, 1.0), -1.0);
        assert!((press.value(icon_button::ICON_X, 3.0) + 2.0).abs() < 1e-6);
        assert!((press.value(icon_button::LIT, 3.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn active_buttons_stay_primary_on_hover() {
        let pose = icon_button_pose(Gesture::Hover, true, IconMotion::Default);
        assert_eq!(pose[icon_button::LIT], Target::To(0.0));
        assert_eq!(pose[icon_button::ON], Target::To(1.0));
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
