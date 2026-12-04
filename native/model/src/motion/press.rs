//! `whileHover` / `whileTap`: a set of values that move to a pose for each gesture, as Framer's
//! variants do. A pose may leave a value where it is (a variant that does not set it), and a
//! value may jump to a start before it springs (Framer's first keyframe).

use super::{Animated, Transition};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gesture {
    #[default]
    Rest,
    /// `animate="active"`.
    Active,
    Hover,
    Tap,
}

impl Gesture {
    /// Framer's priority: a press beats hover, which beats `animate`.
    pub fn of(active: bool, hovered: bool, pressed: bool) -> Self {
        if pressed {
            Self::Tap
        } else if hovered {
            Self::Hover
        } else if active {
            Self::Active
        } else {
            Self::Rest
        }
    }
}

/// One value's target in a pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// The variant does not set it: it stays where it is.
    Keep,
    To(f64),
    /// Keyframes under a spring: Framer jumps to the first and springs to the last.
    From(f64, f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pressable {
    pub hovered: bool,
    pub pressed: bool,
    values: Vec<Animated>,
}

impl Pressable {
    /// Values resting at their first pose, each with its own transition.
    pub fn new(values: impl IntoIterator<Item = (f64, Transition)>) -> Self {
        Self {
            hovered: false,
            pressed: false,
            values: values
                .into_iter()
                .map(|(value, transition)| Animated::new(value, transition))
                .collect(),
        }
    }

    pub fn value(&self, index: usize, now: f64) -> f64 {
        self.values.get(index).map_or(0.0, |value| value.value(now))
    }

    pub fn is_animating(&self, now: f64) -> bool {
        self.values.iter().any(|value| !value.is_done(now))
    }

    /// Moves every value to `pose`. `instant(index)` jumps it instead (Reduce motion).
    pub fn pose(&mut self, pose: &[Target], now: f64, instant: impl Fn(usize) -> bool) {
        for (index, (value, target)) in self.values.iter_mut().zip(pose).enumerate() {
            let (start, to) = match *target {
                Target::Keep => continue,
                Target::To(to) => (None, to),
                Target::From(from, to) => (Some(from), to),
            };
            if instant(index) {
                value.set(to);
                continue;
            }
            if let Some(start) = start {
                if value.target() == to {
                    continue;
                }
                value.set(start);
            }
            value.animate_to(to, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn press_beats_hover_beats_active() {
        assert_eq!(Gesture::of(true, true, true), Gesture::Tap);
        assert_eq!(Gesture::of(true, true, false), Gesture::Hover);
        assert_eq!(Gesture::of(true, false, false), Gesture::Active);
        assert_eq!(Gesture::of(false, false, false), Gesture::Rest);
    }

    #[test]
    fn keeps_jumps_and_springs() {
        let spring = Transition::physics(520.0, 30.0, 0.62);
        let mut press = Pressable::new([(0.0, spring), (5.0, spring)]);
        press.pose(&[Target::From(-1.0, -2.0), Target::Keep], 0.0, |_| false);
        assert_eq!(press.value(0, 0.0), -1.0);
        assert!((press.value(0, 2.0) + 2.0).abs() < 1e-6);
        assert_eq!(press.value(1, 0.0), 5.0);
        press.pose(&[Target::To(0.0), Target::To(1.0)], 2.0, |index| index == 1);
        assert_eq!(press.value(1, 2.0), 1.0);
        assert!(press.is_animating(2.01));
    }
}
