//! The hand-over from the "analyzing" placeholder to a freshly decoded waveform: one soft front
//! sweeps left to right, the placeholder bars fading and shrinking as it reaches them while the
//! real waveform grows in right behind it, so the two read as one motion instead of a fade-out
//! next to a hard-edged wipe.

use super::{CubicBezier, Transition};

/// How long the front takes to cross the strip, in seconds.
pub const LENGTH: f64 = 0.8;

/// The width of the front's soft edge, as a fraction of the strip.
pub const SOFT: f32 = 0.18;

/// Where the front is `elapsed` seconds in, from 0 to `1 + SOFT`, so the last column is fully
/// shown when it stops. Eased in and out: it gathers speed, then settles.
pub fn front(elapsed: f64) -> f32 {
    let ease = Transition::tween(LENGTH, CubicBezier(0.45, 0.0, 0.2, 1.0));
    let progress = ease.progress(elapsed.clamp(0.0, LENGTH), 0.0) as f32;
    progress * (1.0 + SOFT)
}

/// How far the front has passed the point `at` (0–1 across the strip): 0 before it arrives,
/// 1 once its soft edge has gone by, smoothstepped in between.
pub fn passed(front: f32, at: f32) -> f32 {
    let t = ((front - at) / SOFT).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A waveform column `passed` by the front: its opacity, and its height as a share of the full
/// peak, growing out of the placeholder's height rather than out of nothing.
pub fn column(passed: f32) -> (f32, f32) {
    (passed, 0.3 + 0.7 * passed)
}

/// A placeholder bar `passed` by the front: its opacity and height scale as it gives way.
pub fn bar(passed: f32) -> (f32, f32) {
    (1.0 - passed, 1.0 - 0.4 * passed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_front_crosses_the_whole_strip() {
        assert_eq!(front(0.0), 0.0);
        assert!((front(LENGTH) - (1.0 + SOFT)).abs() < 1e-4);
        assert!(front(LENGTH / 4.0) < front(LENGTH / 2.0));
        // Everything is shown once it stops, the right edge included.
        assert_eq!(passed(front(LENGTH), 1.0), 1.0);
    }

    #[test]
    fn the_edge_is_soft() {
        assert_eq!(passed(0.5, 0.6), 0.0);
        assert_eq!(passed(0.5 + SOFT, 0.5), 1.0);
        let middle = passed(0.5 + SOFT / 2.0, 0.5);
        assert!((middle - 0.5).abs() < 1e-4);
    }

    #[test]
    fn bars_give_way_as_columns_grow() {
        assert_eq!(bar(0.0), (1.0, 1.0));
        assert_eq!(column(0.0).0, 0.0);
        assert_eq!(bar(1.0).0, 0.0);
        assert_eq!(column(1.0), (1.0, 1.0));
    }
}
