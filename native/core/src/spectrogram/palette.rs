//! The heat palette: black for silence, through navy, violet, red, orange and yellow, to near
//! white at full scale, so quiet detail and a hard cutoff both stand out.

/// Colour stops from silent (0.0) to full scale (1.0).
const STOPS: [(f32, [f32; 3]); 7] = [
    (0.00, [0.0, 0.0, 0.0]),
    (0.18, [10.0, 8.0, 70.0]),
    (0.36, [92.0, 18.0, 140.0]),
    (0.54, [200.0, 30.0, 90.0]),
    (0.70, [245.0, 105.0, 20.0]),
    (0.86, [252.0, 210.0, 40.0]),
    (1.00, [255.0, 255.0, 220.0]),
];

/// The RGB colour for a level from 0.0 (silent) to 1.0 (full scale).
pub fn colour(level: f32) -> [u8; 3] {
    let level = level.clamp(0.0, 1.0);
    let upper = STOPS
        .iter()
        .position(|(at, _)| *at >= level)
        .unwrap_or(STOPS.len() - 1)
        .max(1);
    let ((from_at, from), (to_at, to)) = (STOPS[upper - 1], STOPS[upper]);
    let t = (level - from_at) / (to_at - from_at);
    std::array::from_fn(|channel| (from[channel] + (to[channel] - from[channel]) * t).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_is_black_and_full_scale_is_bright() {
        assert_eq!(colour(0.0), [0, 0, 0]);
        assert_eq!(colour(-1.0), [0, 0, 0]);
        assert_eq!(colour(1.0), [255, 255, 220]);
        assert_eq!(colour(0.70), [245, 105, 20]);
    }
}
