//! Framer's `cubicBezier` (`motion-utils`): binary subdivision for the curve's t at x, as the
//! renderer's `ease: [x1, y1, x2, y2]` transitions use.

const PRECISION: f64 = 0.000_000_1;
const MAX_ITERATIONS: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubicBezier(pub f64, pub f64, pub f64, pub f64);

impl CubicBezier {
    /// Framer's `easeIn`, `easeOut` and `easeInOut`, and the default tween ease.
    pub const EASE_IN: Self = Self(0.42, 0.0, 1.0, 1.0);
    pub const EASE_OUT: Self = Self(0.0, 0.0, 0.58, 1.0);
    pub const EASE_IN_OUT: Self = Self(0.42, 0.0, 0.58, 1.0);
    pub const LINEAR: Self = Self(0.0, 0.0, 1.0, 1.0);
    /// CSS `ease`, what `transition-*` classes use.
    pub const CSS_EASE: Self = Self(0.25, 0.1, 0.25, 1.0);

    pub fn ease(&self, x: f64) -> f64 {
        let Self(x1, y1, x2, y2) = *self;
        if x1 == y1 && x2 == y2 {
            return x;
        }
        if x <= 0.0 || x >= 1.0 {
            return x.clamp(0.0, 1.0);
        }
        let (mut lower, mut upper) = (0.0, 1.0);
        let mut t = 0.5;
        for _ in 0..MAX_ITERATIONS {
            t = lower + (upper - lower) / 2.0;
            let current = curve(t, x1, x2) - x;
            if current.abs() <= PRECISION {
                break;
            }
            if current > 0.0 {
                upper = t;
            } else {
                lower = t;
            }
        }
        curve(t, y1, y2)
    }
}

fn curve(t: f64, a1: f64, a2: f64) -> f64 {
    (((1.0 - 3.0 * a2 + 3.0 * a1) * t + (3.0 * a2 - 6.0 * a1)) * t + 3.0 * a1) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_known_points() {
        assert_eq!(CubicBezier::EASE_OUT.ease(0.0), 0.0);
        assert_eq!(CubicBezier::EASE_OUT.ease(1.0), 1.0);
        // cubic-bezier(0.42, 0, 0.58, 1) is symmetric.
        assert!((CubicBezier::EASE_IN_OUT.ease(0.5) - 0.5).abs() < 1e-4);
        assert!(CubicBezier(0.22, 1.0, 0.36, 1.0).ease(0.3) > 0.8);
    }
}
