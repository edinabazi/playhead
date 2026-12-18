//! Each menu's enter and exit (`initial` → `animate`, then `exit`), as a y offset and opacity.

use playhead_model::motion::{Animated, CubicBezier, Transition};

use super::entry::MenuMotion;

pub struct Presence {
    y: Animated,
    opacity: Animated,
    exiting: bool,
}

/// Framer runs opacity on WAAPI, whose default ease for a bare `duration` is easeOut.
fn fade(duration: f64) -> Transition {
    Transition::tween(duration, CubicBezier::EASE_OUT)
}

fn sleep_spring() -> Transition {
    Transition::physics(520.0, 36.0, 0.6)
}

impl Presence {
    /// `above`: the menu opened over its trigger (the column menu then rises instead).
    pub fn enter(motion: MenuMotion, above: bool, now: f64) -> Self {
        let (y, opacity) = match motion {
            MenuMotion::None => (Animated::new(0.0, fade(0.0)), Animated::new(1.0, fade(0.0))),
            MenuMotion::Columns => (
                Animated::enter(
                    if above { 4.0 } else { -4.0 },
                    0.0,
                    now,
                    Transition::moderate(),
                ),
                Animated::enter(0.0, 1.0, now, fade(0.12)),
            ),
            MenuMotion::Lyrics => (
                Animated::enter(-4.0, 0.0, now, Transition::duration(0.12)),
                Animated::enter(0.0, 1.0, now, fade(0.12)),
            ),
            MenuMotion::Sleep => (
                Animated::enter(-6.0, 0.0, now, sleep_spring()),
                Animated::enter(0.0, 1.0, now, sleep_spring()),
            ),
        };
        Self {
            y,
            opacity,
            exiting: false,
        }
    }

    /// Starts the exit; `false` when the menu has none and goes at once.
    pub fn exit(&mut self, motion: MenuMotion, now: f64) -> bool {
        self.exiting = true;
        match motion {
            MenuMotion::None => return false,
            MenuMotion::Columns => {
                self.y.animate_with(-2.0, now, Transition::duration(0.1));
                self.opacity.animate_with(0.0, now, fade(0.1));
            }
            MenuMotion::Lyrics => self.opacity.animate_with(0.0, now, fade(0.12)),
            MenuMotion::Sleep => {
                self.y.animate_with(-4.0, now, sleep_spring());
                self.opacity.animate_with(0.0, now, sleep_spring());
            }
        }
        true
    }

    pub fn y(&self, now: f64) -> f32 {
        self.y.value(now) as f32
    }

    pub fn opacity(&self, now: f64) -> f32 {
        self.opacity.value(now).clamp(0.0, 1.0) as f32
    }

    pub fn is_exiting(&self) -> bool {
        self.exiting
    }

    pub fn is_done(&self, now: f64) -> bool {
        self.y.is_done(now) && self.opacity.is_done(now)
    }
}
