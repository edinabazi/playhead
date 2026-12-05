//! When a play counts for Recently Played: once the track has played for 30 seconds, or for
//! half its length if it is shorter than a minute, the rule scrobblers use. A track skipped
//! before then never shows up as played.

/// The most a track needs to play before it counts.
const COUNTS_AFTER: f64 = 30.0;

pub fn counts_as_play(position: f64, duration: f64) -> bool {
    let needed = if duration > 0.0 {
        COUNTS_AFTER.min(duration / 2.0)
    } else {
        COUNTS_AFTER
    };
    position >= needed
}

#[cfg(test)]
mod tests {
    use super::counts_as_play;

    #[test]
    fn a_skip_is_not_a_play() {
        assert!(!counts_as_play(5.0, 240.0));
        assert!(!counts_as_play(29.9, 240.0));
        assert!(counts_as_play(30.0, 240.0));
    }

    #[test]
    fn short_tracks_count_at_half_way() {
        assert!(!counts_as_play(9.0, 20.0));
        assert!(counts_as_play(10.0, 20.0));
        // An unknown length waits the full 30 seconds.
        assert!(!counts_as_play(20.0, 0.0));
    }
}
