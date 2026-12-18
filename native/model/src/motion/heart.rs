//! `FavoriteHeartButton.tsx`: loving a track pops the heart, bursts a ring outward and throws
//! six sparks; un-loving squashes the heart once. Only real changes animate, never a heart that
//! mounts already loved.

use super::CubicBezier;

const EASE: CubicBezier = CubicBezier(0.18, 0.9, 0.26, 1.0);
const RING: f64 = 0.58;
const SPARKS: f64 = 0.6;

/// `(x, y, size)` of each spark, from the button's centre.
pub const SPARK_OFFSETS: [(f32, f32, f32); 6] = [
    (0.0, -29.0, 5.0),
    (24.0, -17.0, 4.0),
    (25.0, 9.0, 3.0),
    (0.0, 27.0, 4.0),
    (-25.0, 9.0, 5.0),
    (-24.0, -17.0, 3.0),
];

/// Evenly spaced keyframes with `ease` on every segment, at `t` from 0 to 1.
pub fn keyframes(values: &[f64], t: f64, ease: CubicBezier) -> f64 {
    let Some(&last) = values.last() else {
        return 0.0;
    };
    if values.len() == 1 || t >= 1.0 {
        return last;
    }
    let segments = (values.len() - 1) as f64;
    let position = t.max(0.0) * segments;
    let index = (position.floor() as usize).min(values.len() - 2);
    let local = ease.ease(position - index as f64);
    values[index] + (values[index + 1] - values[index]) * local
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spark {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub opacity: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeartFrame {
    pub icon_scale: f32,
    /// The ring's scale and opacity while it bursts.
    pub ring: Option<(f32, f32)>,
    pub sparks: Vec<Spark>,
    pub animating: bool,
}

/// The heart `elapsed` seconds after it changed to `loved`. With Reduce motion positions and
/// sizes jump to their ends and only the fades play.
pub fn heart(loved: bool, elapsed: Option<f64>, reduced: bool) -> HeartFrame {
    let Some(elapsed) = elapsed else {
        return HeartFrame {
            icon_scale: 1.0,
            ring: None,
            sparks: Vec::new(),
            animating: false,
        };
    };
    let pop = if loved { 0.62 } else { 0.24 };
    let icon_scale = if reduced {
        1.0
    } else if loved {
        keyframes(&[1.0, 0.88, 1.2, 0.98, 1.04, 1.0], elapsed / pop, EASE)
    } else {
        keyframes(&[1.0, 0.9, 1.0], elapsed / pop, EASE)
    };
    let ring = (loved && elapsed < RING).then(|| {
        let p = EASE.ease(elapsed / RING);
        let scale = if reduced { 2.05 } else { 0.45 + 1.6 * p };
        (scale as f32, (0.58 * (1.0 - p)) as f32)
    });
    let sparks = if loved && elapsed < SPARKS {
        let t = elapsed / SPARKS;
        let travel = if reduced { 1.0 } else { EASE.ease(t) };
        let scale = if reduced {
            0.2
        } else {
            keyframes(&[0.45, 1.08, 0.2], t, EASE)
        };
        let opacity = keyframes(&[0.0, 0.95, 0.0], t, EASE) as f32;
        SPARK_OFFSETS
            .iter()
            .map(|&(x, y, size)| Spark {
                x: x * travel as f32,
                y: y * travel as f32,
                size: size * scale as f32,
                opacity,
            })
            .collect()
    } else {
        Vec::new()
    };
    HeartFrame {
        icon_scale: icon_scale as f32,
        ring,
        sparks,
        animating: elapsed < pop.max(if loved { SPARKS } else { 0.0 }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyframes_hit_every_value() {
        let values = [1.0, 0.88, 1.2, 0.98, 1.04, 1.0];
        assert_eq!(keyframes(&values, 0.0, EASE), 1.0);
        assert!((keyframes(&values, 0.4, EASE) - 1.2).abs() < 1e-9);
        assert_eq!(keyframes(&values, 1.0, EASE), 1.0);
    }

    #[test]
    fn loving_bursts_and_settles() {
        let start = heart(true, Some(0.0), false);
        assert_eq!(start.ring, Some((0.45, 0.58)));
        assert_eq!(start.sparks.len(), 6);
        let done = heart(true, Some(0.7), false);
        assert!(!done.animating && done.ring.is_none() && done.sparks.is_empty());
        assert_eq!(done.icon_scale, 1.0);
        assert!(heart(false, Some(0.0), false).sparks.is_empty());
    }
}
