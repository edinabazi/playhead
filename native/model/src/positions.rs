//! Remembered play positions, ported from `track-positions.ts`.

use std::collections::BTreeMap;

/// Positions this close to either end aren't worth resuming from.
const EDGE_SECONDS: f64 = 3.0;

pub fn remember(
    positions: &mut BTreeMap<String, f64>,
    track_id: &str,
    time: f64,
    duration: Option<f64>,
) {
    let near_end =
        duration.is_some_and(|duration| duration > 0.0 && time >= duration - EDGE_SECONDS);
    if !time.is_finite() || time < EDGE_SECONDS || near_end {
        positions.remove(track_id);
    } else {
        positions.insert(track_id.to_string(), time);
    }
}

pub fn resume_position(saved: Option<f64>, duration: Option<f64>) -> f64 {
    let Some(saved) = saved.filter(|saved| saved.is_finite() && *saved >= EDGE_SECONDS) else {
        return 0.0;
    };
    if duration.is_some_and(|duration| duration > 0.0 && saved >= duration - EDGE_SECONDS) {
        return 0.0;
    }
    saved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_are_not_remembered() {
        let mut positions = BTreeMap::new();
        remember(&mut positions, "a", 2.0, Some(100.0));
        assert!(positions.is_empty());
        remember(&mut positions, "a", 50.0, Some(100.0));
        assert_eq!(positions["a"], 50.0);
        remember(&mut positions, "a", 98.0, Some(100.0));
        assert!(positions.is_empty());
        assert_eq!(resume_position(Some(50.0), Some(100.0)), 50.0);
        assert_eq!(resume_position(Some(99.0), Some(100.0)), 0.0);
    }
}
