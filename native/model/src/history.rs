//! When a play counts for Recently Played. By default once the track has played for 30
//! seconds, or for half its length if it is shorter than a minute, the rule scrobblers use;
//! Settings can ask for halfway or near the end instead. A track skipped before then never
//! shows up as played.

use crate::settings::PlayCounts;

/// The most a track needs to play before it counts, by default.
const COUNTS_AFTER: f64 = 30.0;
/// "Near the end": this share of the track, so a fade or a skipped outro still counts.
const NEAR_THE_END: f64 = 0.9;

pub fn counts_as_play(position: f64, duration: f64, rule: PlayCounts) -> bool {
    let needed = match (rule, duration > 0.0) {
        (_, false) => COUNTS_AFTER,
        (PlayCounts::After30Seconds, true) => COUNTS_AFTER.min(duration / 2.0),
        (PlayCounts::Halfway, true) => duration / 2.0,
        (PlayCounts::NearTheEnd, true) => duration * NEAR_THE_END,
    };
    position >= needed
}

#[cfg(test)]
mod tests {
    use super::counts_as_play;
    use crate::settings::PlayCounts;

    fn default_rule(position: f64, duration: f64) -> bool {
        counts_as_play(position, duration, PlayCounts::After30Seconds)
    }

    #[test]
    fn a_skip_is_not_a_play() {
        assert!(!default_rule(5.0, 240.0));
        assert!(!default_rule(29.9, 240.0));
        assert!(default_rule(30.0, 240.0));
    }

    #[test]
    fn short_tracks_count_at_half_way() {
        assert!(!default_rule(9.0, 20.0));
        assert!(default_rule(10.0, 20.0));
        // An unknown length waits the full 30 seconds.
        assert!(!default_rule(20.0, 0.0));
    }

    #[test]
    fn stricter_rules_wait_longer() {
        assert!(!counts_as_play(60.0, 240.0, PlayCounts::Halfway));
        assert!(counts_as_play(120.0, 240.0, PlayCounts::Halfway));
        assert!(!counts_as_play(200.0, 240.0, PlayCounts::NearTheEnd));
        assert!(counts_as_play(216.0, 240.0, PlayCounts::NearTheEnd));
    }
}
