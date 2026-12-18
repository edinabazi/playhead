//! Framer Motion's spring (`motion-dom` `generators/spring.mjs`). A spring given as
//! `{ duration, bounce }` is resolved to stiffness and damping the way Framer does
//! (`findSpring`) and ends exactly at `duration`; one given as `{ stiffness, damping, mass }`
//! runs until it settles.

/// Framer's limits on duration-based springs.
const MIN_DAMPING: f64 = 0.05;
const MAX_DAMPING: f64 = 1.0;
const MIN_DURATION: f64 = 0.01;
const MAX_DURATION: f64 = 10.0;
const SAFE_MIN: f64 = 0.001;
const ROOT_ITERATIONS: usize = 12;
/// When a physics spring counts as settled, on the 0–1 scale.
const REST_DELTA: f64 = 0.001;
const REST_SPEED: f64 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub stiffness: f64,
    pub damping: f64,
    pub mass: f64,
    /// Set for springs resolved from a duration: the animation ends (and snaps) here, in seconds.
    pub duration: Option<f64>,
}

impl Spring {
    /// `{ type: "spring", stiffness, damping, mass }`.
    pub const fn physics(stiffness: f64, damping: f64, mass: f64) -> Self {
        Self {
            stiffness,
            damping,
            mass,
            duration: None,
        }
    }

    /// `{ type: "spring", duration, bounce }`, duration in seconds (`findSpring`).
    pub fn from_duration(duration: f64, bounce: f64) -> Self {
        let ratio = (1.0 - bounce).clamp(MIN_DAMPING, MAX_DAMPING);
        let duration = duration.clamp(MIN_DURATION, MAX_DURATION);
        let undamped = find_undamped_frequency(duration, ratio);
        if undamped.is_nan() {
            return Self {
                stiffness: 100.0,
                damping: 10.0,
                mass: 1.0,
                duration: Some(duration),
            };
        }
        let stiffness = undamped * undamped;
        Self {
            stiffness,
            damping: ratio * 2.0 * stiffness.sqrt(),
            mass: 1.0,
            duration: Some(duration),
        }
    }

    fn undamped_frequency(&self) -> f64 {
        (self.stiffness / self.mass).sqrt()
    }

    fn damping_ratio(&self) -> f64 {
        self.damping / (2.0 * (self.stiffness * self.mass).sqrt())
    }

    /// Where the spring is at `t` seconds, going from 0 to 1 with `velocity` (in 0–1 units per
    /// second) at the start. May overshoot 1.
    pub fn position(&self, t: f64, velocity: f64) -> f64 {
        if t <= 0.0 {
            return 0.0;
        }
        if let Some(duration) = self.duration {
            if t >= duration {
                return 1.0;
            }
        }
        let omega = self.undamped_frequency();
        let zeta = self.damping_ratio();
        let decay = (-zeta * omega * t).exp();
        let lead = zeta * omega - velocity;
        if zeta < 1.0 {
            let damped = omega * (1.0 - zeta * zeta).sqrt();
            1.0 - decay * ((damped * t).cos() + lead / damped * (damped * t).sin())
        } else if zeta == 1.0 {
            1.0 - (-omega * t).exp() * (1.0 + (omega - velocity) * t)
        } else {
            let damped = omega * (zeta * zeta - 1.0).sqrt();
            let at = (damped * t).min(300.0);
            1.0 - decay * (at.cosh() + lead / damped * at.sinh())
        }
    }

    /// Speed at `t` seconds, in 0–1 units per second.
    pub fn velocity(&self, t: f64, velocity: f64) -> f64 {
        const STEP: f64 = 0.0005;
        if self.duration.is_some_and(|duration| t >= duration) {
            return 0.0;
        }
        (self.position(t + STEP, velocity) - self.position((t - STEP).max(0.0), velocity))
            / (t + STEP - (t - STEP).max(0.0))
    }

    /// How long the spring runs, in seconds: its duration, or until it settles.
    pub fn settle_time(&self, velocity: f64) -> f64 {
        if let Some(duration) = self.duration {
            return duration;
        }
        let mut t = 0.0;
        while t < MAX_DURATION {
            t += 0.001;
            let position = self.position(t, velocity);
            if (1.0 - position).abs() <= REST_DELTA
                && self.velocity(t, velocity).abs() <= REST_SPEED
            {
                return t;
            }
        }
        MAX_DURATION
    }
}

/// Newton's method on Framer's envelope, as `approximateRoot` does.
fn find_undamped_frequency(duration: f64, ratio: f64) -> f64 {
    let envelope = |frequency: f64| -> f64 {
        if ratio < 1.0 {
            let decay = frequency * ratio;
            let damped = frequency * (1.0 - ratio * ratio).sqrt();
            SAFE_MIN - (decay / damped) * (-decay * duration).exp()
        } else {
            -SAFE_MIN + (-frequency * duration).exp() * (frequency * duration + 1.0)
        }
    };
    let derivative = |frequency: f64| -> f64 {
        if ratio < 1.0 {
            let decay = frequency * ratio;
            let delta = decay * duration;
            let e = ratio * ratio * frequency * frequency * duration;
            let f = (-delta).exp();
            let g = frequency * frequency * (1.0 - ratio * ratio).sqrt();
            let factor = if -envelope(frequency) + SAFE_MIN > 0.0 {
                -1.0
            } else {
                1.0
            };
            factor * (-e * f) / g
        } else {
            (-frequency * duration).exp() * (-frequency * duration * duration)
        }
    };
    let mut frequency = 5.0 / duration;
    for _ in 1..ROOT_ITERATIONS {
        frequency -= envelope(frequency) / derivative(frequency);
    }
    frequency
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_resolve_to_framers_numbers() {
        // `findSpring` in motion-dom 12.43 gives these for `springs.fast` and `.moderate`.
        let fast = Spring::from_duration(0.08, 0.0);
        assert!(
            (fast.stiffness - 13321.24).abs() < 1.0,
            "{}",
            fast.stiffness
        );
        assert!((fast.damping - 230.84).abs() < 0.1, "{}", fast.damping);
        let moderate = Spring::from_duration(0.16, 0.15);
        assert!(
            (moderate.stiffness - 2949.61).abs() < 1.0,
            "{}",
            moderate.stiffness
        );
        assert!(
            (moderate.damping - 92.33).abs() < 0.1,
            "{}",
            moderate.damping
        );
    }

    #[test]
    fn duration_springs_end_at_their_duration() {
        let spring = Spring::from_duration(0.16, 0.15);
        assert_eq!(spring.settle_time(0.0), 0.16);
        assert_eq!(spring.position(0.16, 0.0), 1.0);
        assert!(spring.position(0.08, 0.0) > 0.5);
    }

    #[test]
    fn a_bounce_overshoots_and_no_bounce_does_not() {
        let peak = |spring: Spring| {
            (1..160)
                .map(|ms| spring.position(f64::from(ms) / 1000.0, 0.0))
                .fold(0.0, f64::max)
        };
        assert!(peak(Spring::from_duration(0.16, 0.15)) > 1.0);
        assert!(peak(Spring::from_duration(0.08, 0.0)) <= 1.0);
    }

    #[test]
    fn matches_framer() {
        // `spring({ keyframes: [0, 1], ... }).next(ms)` from motion-dom 12, at 1/4, 1/2 and 3/4.
        let cases = [
            (
                Spring::from_duration(0.08, 0.0),
                [0.67107, 0.94448, 0.99221],
            ),
            (
                Spring::from_duration(0.16, 0.15),
                [0.70295, 0.98612, 1.00558],
            ),
            (
                Spring::from_duration(0.24, 0.15),
                [0.70295, 0.98612, 1.00558],
            ),
        ];
        for (spring, expected) in cases {
            let duration = spring.settle_time(0.0);
            for (share, want) in [0.25, 0.5, 0.75].into_iter().zip(expected) {
                let got = spring.position(duration * share, 0.0);
                assert!(
                    (got - want).abs() < 2e-4,
                    "{spring:?} at {share}: {got} vs {want}"
                );
            }
        }
        let physics = Spring::physics(520.0, 38.0, 0.78);
        assert!((physics.position(0.1, 0.0) - 0.75457).abs() < 2e-4);
    }

    #[test]
    fn physics_springs_settle() {
        let spring = Spring::physics(520.0, 38.0, 0.78);
        let time = spring.settle_time(0.0);
        assert!(time > 0.1 && time < 1.0, "{time}");
        assert!((spring.position(time, 0.0) - 1.0).abs() <= REST_DELTA);
    }

    #[test]
    fn starting_velocity_is_kept() {
        let spring = Spring::physics(500.0, 25.0, 1.0);
        assert!((spring.velocity(0.0, 3.0) - 3.0).abs() < 0.3);
    }
}
