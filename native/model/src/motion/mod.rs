//! Framer Motion's transitions, so the native app moves the way the renderer does: the shared
//! springs (`lib/springs.ts`), duration/bounce and physics springs, cubic-bezier tweens and
//! Framer's defaults when a component gives no transition.

mod animated;
mod bezier;
pub mod buttons;
pub mod heart;
mod highlight;
mod press;
pub mod pulse;
pub mod scrub;
mod selection;
pub mod slider;
mod spring;
pub mod sweep;
pub mod track_swap;

pub use animated::Animated;
pub use bezier::CubicBezier;
pub use highlight::{Highlight, Rect};
pub use press::{Gesture, Pressable, Target};
pub use selection::Selection;
pub use spring::Spring;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transition {
    Spring(Spring),
    /// `{ duration, ease }`, duration in seconds.
    Tween {
        duration: f64,
        ease: CubicBezier,
    },
}

impl Transition {
    /// `springs.fast`: `{ duration: 0.08, bounce: 0 }`.
    pub fn fast() -> Self {
        Self::Spring(Spring::from_duration(0.08, 0.0))
    }

    /// `springs.moderate`: `{ duration: 0.16, bounce: 0.15 }`.
    pub fn moderate() -> Self {
        Self::Spring(Spring::from_duration(0.16, 0.15))
    }

    /// `springs.slow`: `{ duration: 0.24, bounce: 0.15 }`.
    pub fn slow() -> Self {
        Self::Spring(Spring::from_duration(0.24, 0.15))
    }

    /// `{ type: "spring", duration, bounce }`.
    pub fn spring(duration: f64, bounce: f64) -> Self {
        Self::Spring(Spring::from_duration(duration, bounce))
    }

    /// `{ type: "spring", stiffness, damping, mass }`.
    pub fn physics(stiffness: f64, damping: f64, mass: f64) -> Self {
        Self::Spring(Spring::physics(stiffness, damping, mass))
    }

    /// `{ duration, ease: [x1, y1, x2, y2] }`.
    pub fn tween(duration: f64, ease: CubicBezier) -> Self {
        Self::Tween { duration, ease }
    }

    /// `{ duration }` with no ease: `animateMotionValue` defaults every value to `easeOut`.
    pub fn duration(duration: f64) -> Self {
        Self::tween(duration, CubicBezier::EASE_OUT)
    }

    /// What Framer uses when a component sets no transition: an under-damped spring for x, y
    /// and rotation, a critically damped one for scale, and a 0.3 s ease for everything else.
    pub fn default_for(value: Value) -> Self {
        match value {
            Value::Translate => Self::physics(500.0, 25.0, 1.0),
            Value::Scale => Self::physics(550.0, 30.0, 1.0),
            Value::ScaleToZero => Self::physics(550.0, 2.0 * 550f64.sqrt(), 1.0),
            Value::Other => Self::tween(0.3, CubicBezier(0.25, 0.1, 0.35, 1.0)),
        }
    }

    /// How long the transition runs, in seconds, starting at `velocity` (0–1 units per second).
    pub fn length(&self, velocity: f64) -> f64 {
        match self {
            Self::Spring(spring) => spring.settle_time(velocity),
            Self::Tween { duration, .. } => *duration,
        }
    }

    /// Progress from 0 to 1 at `t` seconds; springs may overshoot.
    pub fn progress(&self, t: f64, velocity: f64) -> f64 {
        match self {
            Self::Spring(spring) => {
                if t >= spring.settle_time(velocity) {
                    1.0
                } else {
                    spring.position(t, velocity)
                }
            }
            Self::Tween { duration, ease } => {
                if *duration <= 0.0 {
                    1.0
                } else {
                    ease.ease((t / duration).clamp(0.0, 1.0))
                }
            }
        }
    }

    /// Progress from 0 to 1 using a precomputed `length` (`self.length(velocity)`), avoiding
    /// repeated `Spring::settle_time` scans on hot render frames.
    pub fn progress_with_length(&self, t: f64, velocity: f64, length: f64) -> f64 {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= length {
            return 1.0;
        }
        match self {
            Self::Spring(spring) => spring.position(t, velocity),
            Self::Tween { duration, ease } => {
                if *duration <= 0.0 {
                    1.0
                } else {
                    ease.ease((t / duration).clamp(0.0, 1.0))
                }
            }
        }
    }

    /// Speed at `t` seconds in 0–1 units per second. Tweens hand none on, as in Framer.
    fn speed(&self, t: f64, velocity: f64) -> f64 {
        match self {
            Self::Spring(spring) if spring.duration.is_none() => spring.velocity(t, velocity),
            _ => 0.0,
        }
    }
}

/// What kind of value a default transition is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Translate,
    Scale,
    ScaleToZero,
    Other,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tweens_follow_their_ease() {
        let tween = Transition::tween(0.2, CubicBezier::LINEAR);
        assert!((tween.progress(0.1, 0.0) - 0.5).abs() < 1e-9);
        assert_eq!(tween.progress(0.3, 0.0), 1.0);
        assert_eq!(tween.length(0.0), 0.2);
    }

    #[test]
    fn shared_springs_have_framer_lengths() {
        assert_eq!(Transition::fast().length(0.0), 0.08);
        assert_eq!(Transition::moderate().length(0.0), 0.16);
        assert_eq!(Transition::slow().length(0.0), 0.24);
    }
}
