//! `waveform-skeleton-pulse` (`index.css`): the loading placeholder's bars swell and brighten
//! in a wave that runs across them. 1.72 s, `cubic-bezier(0.45, 0, 0.25, 1)` on each keyframe
//! step, played in reverse. Each bar starts `index / count` of a cycle later than the first, so
//! the swell travels left to right (Electron's ran right to left).

use super::CubicBezier;

const CYCLE: f64 = 1.72;

/// `(offset, scaleY, opacity)`.
const KEYFRAMES: [(f64, f64, f64); 5] = [
    (0.0, 0.58, 0.23),
    (0.24, 0.88, 0.36),
    (0.48, 1.18, 0.52),
    (0.72, 0.76, 0.31),
    (1.0, 0.58, 0.23),
];

/// A bar's `(scaleY, opacity)` at `time` seconds.
pub fn waveform_pulse(time: f64, index: usize, count: usize) -> (f64, f64) {
    let lead = -(index as f64) / count.max(1) as f64 * CYCLE;
    let iteration = ((time + lead) / CYCLE).rem_euclid(1.0);
    // `animation-direction: reverse`.
    let progress = 1.0 - iteration;
    let ease = CubicBezier(0.45, 0.0, 0.25, 1.0);
    for pair in KEYFRAMES.windows(2) {
        let ((start, scale_a, opacity_a), (end, scale_b, opacity_b)) = (pair[0], pair[1]);
        if progress <= end {
            let local = ease.ease((progress - start) / (end - start));
            return (
                scale_a + (scale_b - scale_a) * local,
                opacity_a + (opacity_b - opacity_a) * local,
            );
        }
    }
    (KEYFRAMES[0].1, KEYFRAMES[0].2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_at_the_middle_keyframe() {
        // Reverse: progress 0.48 is reached at iteration 0.52.
        let (scale, opacity) = waveform_pulse(0.52 * CYCLE, 0, 64);
        assert!((scale - 1.18).abs() < 1e-6 && (opacity - 0.52).abs() < 1e-6);
        let (scale, _) = waveform_pulse(0.0, 0, 64);
        assert!((scale - 0.58).abs() < 1e-6);
    }

    #[test]
    fn the_swell_travels_left_to_right() {
        // A bar further right reaches the same pose later.
        assert_eq!(
            waveform_pulse(CYCLE / 2.0, 32, 64),
            waveform_pulse(0.0, 0, 64)
        );
    }
}
