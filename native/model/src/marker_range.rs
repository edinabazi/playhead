//! Named-marker playback bounds: start a track at a named marker (e.g. "Breakdown") and/or
//! advance to the next track at another named marker (e.g. "Outro").

use crate::records::TrackMarker;
use crate::settings::MarkerPlaybackSettings;

/// Minimum time between the resolved start and end markers, or from 0:00 to an end marker, so
/// malformed or identical marker names never cause an instant skip loop.
const MIN_GAP_SECONDS: f64 = 0.25;
/// Don't treat a start marker sitting right on EOF as a usable start point.
const MIN_END_MARGIN_SECONDS: f64 = 0.1;

/// Resolved start and end positions (in seconds) for a single track under the current
/// [`MarkerPlaybackSettings`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MarkerRange {
    pub start: Option<f64>,
    pub end: Option<f64>,
}

impl MarkerRange {
    /// Resolves the start and end marker times for `markers` on a track of length `duration`
    /// seconds (`0.0` if duration is not yet known).
    pub fn resolve(
        markers: &[TrackMarker],
        duration: f64,
        settings: &MarkerPlaybackSettings,
    ) -> Self {
        if !settings.enabled || markers.is_empty() {
            return Self::default();
        }
        let earliest = |names: &str, min: f64, max: f64| {
            let names = names.trim().to_lowercase();
            if names.is_empty() {
                return None;
            }
            markers
                .iter()
                .filter(|m| m.time.is_finite() && m.time >= min && m.time <= max)
                .filter(|m| {
                    let label = m.label.trim().to_lowercase();
                    !label.is_empty() && names.split(',').any(|name| name.trim() == label)
                })
                .map(|m| m.time)
                .reduce(f64::min)
        };
        let limit = if duration > 0.0 {
            duration
        } else {
            f64::INFINITY
        };
        let start = earliest(&settings.start_marker, 0.0, limit)
            .filter(|&time| time < limit - MIN_END_MARGIN_SECONDS);
        let min_end = start.unwrap_or(0.0) + MIN_GAP_SECONDS;
        let end = earliest(&settings.end_marker, min_end, limit);
        Self { start, end }
    }

    pub fn is_active(self) -> bool {
        self.start.is_some() || self.end.is_some()
    }

    /// Position to load a track at when starting or resuming. A non-zero remembered resume
    /// position wins; otherwise the resolved start marker (or `0.0`) is used.
    pub fn initial_position(self, saved_resume: Option<f64>) -> f64 {
        if let Some(pos) = saved_resume.filter(|&p| p.is_finite() && p > 0.0) {
            return pos;
        }
        self.start.unwrap_or(0.0)
    }

    /// Position to restart from (e.g. Repeat One or Stop at end of queue).
    pub fn restart_position(self) -> f64 {
        self.start.unwrap_or(0.0)
    }

    /// Whether the end-marker auto-advance should be armed after starting or seeking to
    /// `position`. Seeking past the end marker disarms it so the user can listen to the outro.
    pub fn should_arm_end(self, position: f64) -> bool {
        self.end.is_some_and(|end| position < end)
    }

    /// Whether playback has reached the armed end marker and should advance.
    pub fn reached_end(self, position: f64, armed: bool) -> bool {
        armed && self.end.is_some_and(|end| position >= end)
    }

    /// Whether `time` falls in the skipped intro or skipped outro region (for waveform dimming).
    pub fn is_skipped(self, time: f64) -> bool {
        self.start.is_some_and(|s| time < s) || self.end.is_some_and(|e| time > e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marker(label: &str, time: f64) -> TrackMarker {
        TrackMarker {
            id: format!("{label}-{time}"),
            time,
            label: label.into(),
            color: None,
            slot: None,
            extra: Default::default(),
        }
    }

    fn settings(enabled: bool, start: &str, end: &str) -> MarkerPlaybackSettings {
        MarkerPlaybackSettings {
            enabled,
            start_marker: start.into(),
            end_marker: end.into(),
        }
    }

    #[test]
    fn disabled_or_empty_settings_return_empty_range() {
        let markers = [marker("Breakdown", 60.0), marker("Outro", 210.0)];
        assert_eq!(
            MarkerRange::resolve(&markers, 240.0, &settings(false, "Breakdown", "Outro")),
            MarkerRange::default()
        );
        assert_eq!(
            MarkerRange::resolve(&markers, 240.0, &settings(true, "  ", "")),
            MarkerRange::default()
        );
    }

    #[test]
    fn matches_case_insensitively_and_trims_whitespace() {
        let markers = [marker("  breakdown ", 62.5), marker("OUTRO", 205.0)];
        let range = MarkerRange::resolve(&markers, 240.0, &settings(true, "Breakdown", " outro "));
        assert_eq!(range.start, Some(62.5));
        assert_eq!(range.end, Some(205.0));
        assert!(range.is_active());
    }

    #[test]
    fn works_with_only_start_or_only_end_configured_or_present() {
        let markers = [marker("Breakdown", 45.0), marker("Outro", 190.0)];
        assert_eq!(
            MarkerRange::resolve(&markers, 240.0, &settings(true, "Breakdown", "")),
            MarkerRange {
                start: Some(45.0),
                end: None,
            }
        );
        assert_eq!(
            MarkerRange::resolve(&markers, 240.0, &settings(true, "", "Outro")),
            MarkerRange {
                start: None,
                end: Some(190.0),
            }
        );
        assert_eq!(
            MarkerRange::resolve(&markers, 240.0, &settings(true, "Drop", "Outro")),
            MarkerRange {
                start: None,
                end: Some(190.0),
            }
        );
        assert_eq!(
            MarkerRange::resolve(&markers, 240.0, &settings(true, "Breakdown", "Fade")),
            MarkerRange {
                start: Some(45.0),
                end: None,
            }
        );
    }

    #[test]
    fn picks_earliest_start_and_earliest_end_after_start() {
        let markers = [
            marker("Outro", 10.0),
            marker("Breakdown", 90.0),
            marker("Breakdown", 40.0),
            marker("Outro", 220.0),
            marker("Outro", 180.0),
        ];
        let range = MarkerRange::resolve(&markers, 240.0, &settings(true, "Breakdown", "Outro"));
        assert_eq!(range.start, Some(40.0));
        assert_eq!(range.end, Some(180.0));
    }

    #[test]
    fn comma_separated_names_use_track_order_and_skip_invalid_ends() {
        let markers = [
            marker("Breakdown", 60.0),
            marker("  VERSE 1 ", 20.0),
            marker("Outro", 10.0),
            marker("Fade", 20.1),
            marker("Outro", 110.0),
            marker("Fade", 80.0),
            marker("", 1.0),
            marker("Verse", 2.0),
        ];
        let prefs = settings(true, "Breakdown, , verse 1, Verse 1,", "outro, FADE");
        let range = MarkerRange::resolve(&markers, 120.0, &prefs);
        assert_eq!(range.start, Some(20.0));
        assert_eq!(range.end, Some(80.0));
        assert_eq!(
            MarkerRange::resolve(&markers, 120.0, &settings(true, ", ,", " , ")),
            MarkerRange::default()
        );
    }

    #[test]
    fn marker_lists_obey_track_bounds_even_with_unknown_duration() {
        let markers = [marker("Drop", 59.95), marker("End", 70.0)];
        let prefs = settings(true, "Verse, Drop", "Outro, End");
        assert_eq!(
            MarkerRange::resolve(&markers, 60.0, &prefs),
            MarkerRange::default()
        );
        let range = MarkerRange::resolve(&markers, 0.0, &prefs);
        assert_eq!(range.start, Some(59.95));
        assert_eq!(range.end, Some(70.0));
    }

    #[test]
    fn ignores_end_marker_at_or_before_start_marker() {
        let markers = [marker("Outro", 30.0), marker("Breakdown", 60.0)];
        let range = MarkerRange::resolve(&markers, 240.0, &settings(true, "Breakdown", "Outro"));
        assert_eq!(range.start, Some(60.0));
        assert_eq!(range.end, None);

        // Same name on a single marker must not create a zero-length loop.
        let single = [marker("Cue", 50.0)];
        let same = MarkerRange::resolve(&single, 240.0, &settings(true, "Cue", "Cue"));
        assert_eq!(same.start, Some(50.0));
        assert_eq!(same.end, None);
    }

    #[test]
    fn arming_respects_manual_seek_past_end_marker() {
        let range = MarkerRange {
            start: Some(40.0),
            end: Some(180.0),
        };
        assert_eq!(range.initial_position(None), 40.0);
        assert_eq!(range.initial_position(Some(0.0)), 40.0);
        assert_eq!(range.initial_position(Some(95.0)), 95.0);
        assert!(range.should_arm_end(40.0));
        assert!(range.should_arm_end(10.0));
        assert!(!range.should_arm_end(180.0));
        assert!(!range.should_arm_end(200.0));
        assert!(!range.reached_end(179.9, true));
        assert!(range.reached_end(180.0, true));
        assert!(!range.reached_end(200.0, false));
        assert!(range.is_skipped(10.0));
        assert!(!range.is_skipped(100.0));
        assert!(range.is_skipped(200.0));
    }
}
