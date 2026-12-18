//! Moving and looping by musical bars, from the track's BPM. A bar is four beats (4/4). There's
//! no beat grid, so jumps and loops count from the playhead rather than snapping to downbeats:
//! from a downbeat (a hot cue, say) they land on downbeats.

use crate::playback_loop::{normalize, PlaybackLoop};

const BEATS_PER_BAR: f64 = 4.0;
/// `[` / `]`, and with ⌥.
pub const JUMP_BARS: f64 = 8.0;
pub const LONG_JUMP_BARS: f64 = 16.0;
/// The loop `O` sets.
pub const LOOP_BARS: f64 = 4.0;
/// Halving and doubling stay within these.
const SHORTEST_LOOP_BARS: f64 = 0.5;
const LONGEST_LOOP_BARS: f64 = 32.0;
/// BPMs outside this are misreadings.
const BPM_RANGE: std::ops::RangeInclusive<f64> = 40.0..=300.0;

/// One bar's length in seconds, when the BPM is believable.
pub fn bar_seconds(bpm: Option<f64>) -> Option<f64> {
    bpm.filter(|bpm| BPM_RANGE.contains(bpm))
        .map(|bpm| BEATS_PER_BAR * 60.0 / bpm)
}

/// Where a jump of `bars` (negative goes back) from `position` lands: the start at the
/// earliest, and nowhere when it would run off the end.
pub fn jump(position: f64, bars: f64, bar: f64, duration: f64) -> Option<f64> {
    let target = position + bars * bar;
    (target < duration).then_some(target.max(0.0))
}

/// A loop `bars` long starting at `position`, cut short by the track's end.
pub fn bar_loop(position: f64, bars: f64, bar: f64, duration: f64) -> Option<PlaybackLoop> {
    normalize(position, position + bars * bar, duration)
}

/// The loop moved by `by` seconds, if it still fits in the track.
pub fn shifted(section: PlaybackLoop, by: f64, duration: f64) -> Option<PlaybackLoop> {
    let (start, end) = (section.start + by, section.end + by);
    (start >= 0.0 && end <= duration).then_some(PlaybackLoop { start, end })
}

/// The loop halved (`factor` 0.5) or doubled (2), keeping its start. With a BPM it stays
/// between half a bar and 32 bars; without one, any loop still halves and doubles.
pub fn resized(
    section: PlaybackLoop,
    factor: f64,
    bar: Option<f64>,
    duration: f64,
) -> Option<PlaybackLoop> {
    let length = section.end - section.start;
    let mut wanted = length * factor;
    if let Some(bar) = bar {
        wanted = wanted.clamp(SHORTEST_LOOP_BARS * bar, LONGEST_LOOP_BARS * bar);
    }
    let next = normalize(section.start, section.start + wanted, duration)?;
    ((next.end - section.end).abs() > 1e-6).then_some(next)
}

/// "4 bars", "1 bar", "½ bar", or "2.5 bars" for a loop drawn by hand.
pub fn bars_label(seconds: f64, bar: f64) -> String {
    let bars = seconds / bar;
    let rounded = (bars * 4.0).round() / 4.0;
    match rounded {
        r if (r - 0.5).abs() < 1e-9 => "½ bar".into(),
        r if (r - 1.0).abs() < 1e-9 => "1 bar".into(),
        r => format!("{r} bars"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_come_from_a_believable_bpm() {
        assert_eq!(bar_seconds(Some(120.0)), Some(2.0));
        assert_eq!(bar_seconds(Some(0.0)), None);
        assert_eq!(bar_seconds(None), None);
    }

    #[test]
    fn jumps_clamp_at_the_start_and_stop_before_the_end() {
        assert_eq!(jump(30.0, 8.0, 2.0, 200.0), Some(46.0));
        assert_eq!(jump(10.0, -8.0, 2.0, 200.0), Some(0.0));
        assert_eq!(jump(190.0, 8.0, 2.0, 200.0), None);
    }

    #[test]
    fn loops_are_made_moved_and_resized_in_bars() {
        let four = bar_loop(10.0, 4.0, 2.0, 200.0).unwrap();
        assert_eq!((four.start, four.end), (10.0, 18.0));
        assert_eq!(shifted(four, 16.0, 200.0).map(|l| l.start), Some(26.0));
        assert_eq!(shifted(four, -16.0, 200.0), None);
        let eight = resized(four, 2.0, Some(2.0), 200.0).unwrap();
        assert_eq!(eight.end, 26.0);
        let half = PlaybackLoop {
            start: 10.0,
            end: 11.0,
        };
        assert_eq!(
            resized(half, 0.5, Some(2.0), 200.0),
            None,
            "half a bar is the floor"
        );
        assert_eq!(resized(half, 0.5, None, 200.0).map(|l| l.end), Some(10.5));
        assert_eq!(bars_label(8.0, 2.0), "4 bars");
        assert_eq!(bars_label(1.0, 2.0), "½ bar");
        assert_eq!(bars_label(2.0, 2.0), "1 bar");
    }
}
