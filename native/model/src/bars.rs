//! The playing-track indicator's motion (`now-playing-bars.ts`): each bar follows the same
//! keyframes over a 2.18 s cycle, offset by its own delay, sampled ten times a second.

use std::time::Duration;

pub const CYCLE_SECONDS: f64 = 2.18;
const RESTING_TIME_SECONDS: f64 = 0.6;
/// How often the bars move in GPUI fallback mode (non-macOS or under an active overlay).
pub const TICK: Duration = Duration::from_millis(100);
/// Each bar's offset into the cycle, left to right.
pub const DELAYS: [f64; 4] = [0.22, 0.0, 0.33, 0.11];

/// `(at, scale, opacity)`.
pub const KEYFRAMES: [(f64, f32, f32); 7] = [
    (0.0, 0.5, 0.55),
    (0.17, 0.78, 0.78),
    (0.31, 0.43, 0.58),
    (0.48, 1.0, 1.0),
    (0.66, 0.62, 0.7),
    (0.82, 0.88, 0.86),
    (1.0, 0.5, 0.55),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarPose {
    /// Height as a share of the bar's full height.
    pub scale: f32,
    pub opacity: f32,
}

fn ease_in_out(progress: f64) -> f64 {
    progress * progress * (3.0 - 2.0 * progress)
}

pub fn sample(time_seconds: f64, delay_seconds: f64) -> BarPose {
    let elapsed = (time_seconds - delay_seconds).max(0.0);
    let phase = (elapsed % CYCLE_SECONDS) / CYCLE_SECONDS;
    let next_index = KEYFRAMES
        .iter()
        .position(|(at, _, _)| *at > phase)
        .unwrap_or(KEYFRAMES.len());
    let next = KEYFRAMES[next_index.min(KEYFRAMES.len() - 1)];
    let previous = KEYFRAMES[next_index.saturating_sub(1)];
    let span = next.0 - previous.0;
    let progress = if span > 0.0 {
        ease_in_out((phase - previous.0) / span) as f32
    } else {
        0.0
    };
    BarPose {
        scale: previous.1 + (next.1 - previous.1) * progress,
        opacity: previous.2 + (next.2 - previous.2) * progress,
    }
}

/// The still pose while the window is in the background.
pub fn resting(delay_seconds: f64) -> BarPose {
    sample(RESTING_TIME_SECONDS + delay_seconds, delay_seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn follows_the_keyframes_over_its_cycle() {
        assert_eq!(
            sample(0.0, 0.0),
            BarPose {
                scale: 0.5,
                opacity: 0.55
            }
        );
        let peak = sample(0.48 * CYCLE_SECONDS, 0.0);
        assert!(close(peak.scale, 1.0) && close(peak.opacity, 1.0));
        assert!(close(sample(CYCLE_SECONDS, 0.0).scale, 0.5));
    }

    #[test]
    fn offsets_each_bar_and_keeps_poses_in_range() {
        assert_eq!(sample(0.22, 0.22), sample(0.0, 0.0));
        let mut time = 0.0;
        while time < 5.0 {
            let pose = sample(time, 0.33);
            assert!((0.43..=1.0).contains(&pose.scale));
            time += 0.07;
        }
        assert_eq!(resting(0.11), sample(0.71, 0.11));
    }
}
