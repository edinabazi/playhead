//! A value that animates toward a target and can be sent somewhere else mid-flight, like a
//! Framer motion value: the new animation starts where the value is, keeping its speed for
//! physics springs (Framer drops it for duration springs and tweens).

use super::Transition;

#[derive(Clone, Debug, PartialEq)]
pub struct Animated {
    from: f64,
    to: f64,
    /// When the current animation started, in seconds on the caller's clock.
    start: f64,
    delay: f64,
    /// Starting speed in 0–1 units per second of the current leg.
    velocity: f64,
    /// Cached `transition.length(velocity)` for the current leg (`0.0` while resting) so
    /// `value()` and `is_done()` never re-run `Spring::settle_time` on every frame (#82).
    length: f64,
    transition: Transition,
}

impl Animated {
    /// A value resting at `value`.
    pub fn new(value: f64, transition: Transition) -> Self {
        Self {
            from: value,
            to: value,
            start: 0.0,
            delay: 0.0,
            velocity: 0.0,
            length: 0.0,
            transition,
        }
    }

    /// A value that animates from `from` to `to`, starting at `now` (`initial` → `animate`).
    pub fn enter(from: f64, to: f64, now: f64, transition: Transition) -> Self {
        let length = if from == to {
            0.0
        } else {
            transition.length(0.0)
        };
        Self {
            from,
            to,
            start: now,
            delay: 0.0,
            velocity: 0.0,
            length,
            transition,
        }
    }

    pub fn with_delay(mut self, delay: f64) -> Self {
        self.delay = delay;
        self
    }

    pub fn target(&self) -> f64 {
        self.to
    }

    fn elapsed(&self, now: f64) -> f64 {
        (now - self.start - self.delay).max(0.0)
    }

    pub fn value(&self, now: f64) -> f64 {
        if self.from == self.to {
            return self.to;
        }
        let elapsed = self.elapsed(now);
        if elapsed <= 0.0 {
            return self.from;
        }
        if elapsed >= self.length {
            return self.to;
        }
        let progress = self
            .transition
            .progress_with_length(elapsed, self.velocity, self.length);
        self.from + (self.to - self.from) * progress
    }

    pub fn is_done(&self, now: f64) -> bool {
        self.from == self.to || self.elapsed(now) >= self.length
    }

    /// Sends the value to `to` from wherever it is now. Does nothing if it is already headed
    /// there.
    pub fn animate_to(&mut self, to: f64, now: f64) {
        self.animate_with(to, now, self.transition);
    }

    pub fn animate_with(&mut self, to: f64, now: f64, transition: Transition) {
        if to == self.to && transition == self.transition {
            return;
        }
        let current = self.value(now);
        let speed = if self.is_done(now) {
            0.0
        } else {
            self.transition.speed(self.elapsed(now), self.velocity) * (self.to - self.from)
        };
        let distance = to - current;
        self.velocity = if distance.abs() > f64::EPSILON {
            speed / distance
        } else {
            0.0
        };
        self.from = current;
        self.to = to;
        self.start = now;
        self.delay = 0.0;
        self.length = if current == to {
            0.0
        } else {
            transition.length(self.velocity)
        };
        self.transition = transition;
    }

    /// Jumps to `value` without animating.
    pub fn set(&mut self, value: f64) {
        self.from = value;
        self.to = value;
        self.velocity = 0.0;
        self.length = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retargets_from_where_it_is() {
        let mut value = Animated::enter(0.0, 100.0, 0.0, Transition::moderate());
        let midway = value.value(0.05);
        value.animate_to(0.0, 0.05);
        assert!((value.value(0.05) - midway).abs() < 1e-9);
        assert!(value.value(0.05 + 0.16) == 0.0);
        assert!(value.is_done(0.3));
    }

    #[test]
    fn delays_hold_the_start() {
        let value = Animated::enter(0.0, 1.0, 0.0, Transition::fast()).with_delay(0.07);
        assert_eq!(value.value(0.05), 0.0);
        assert_eq!(value.value(0.2), 1.0);
    }
}
