//! A section of the track that repeats (`LoopRegion.tsx`): Shift-drag on the waveform draws it,
//! its edges move, and playback jumps back to its start when it reaches the end.

/// Shorter loops are almost always an accidental Shift-click.
const MINIMUM_SECONDS: f64 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaybackLoop {
    pub start: f64,
    pub end: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopDrag {
    /// A new loop from where the drag began.
    Create,
    Start,
    End,
}

/// The loop between two times, or `None` when it is too short.
pub fn normalize(a: f64, b: f64, duration: f64) -> Option<PlaybackLoop> {
    let start = a.min(b).max(0.0);
    let end = a.max(b).min(duration);
    (end - start >= MINIMUM_SECONDS).then_some(PlaybackLoop { start, end })
}

impl PlaybackLoop {
    /// Where a drag of `kind` to `time` leaves the loop; `anchor` is where a new loop began.
    pub fn dragged(
        existing: Option<Self>,
        kind: LoopDrag,
        anchor: f64,
        time: f64,
        duration: f64,
    ) -> Option<Self> {
        match (kind, existing) {
            (LoopDrag::Create, _) => normalize(anchor, time, duration),
            (LoopDrag::Start, Some(current)) => normalize(time, current.end, duration),
            (LoopDrag::End, Some(current)) => normalize(current.start, time, duration),
            _ => None,
        }
    }

    /// Where to jump when playback is at `position`: back to the start once past the end.
    pub fn wrap(&self, position: f64) -> Option<f64> {
        (position >= self.end).then_some(self.start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loops_are_ordered_clamped_and_not_too_short() {
        assert_eq!(
            normalize(10.0, 4.0, 8.0),
            Some(PlaybackLoop {
                start: 4.0,
                end: 8.0
            })
        );
        assert_eq!(normalize(1.0, 1.1, 8.0), None);
        let current = PlaybackLoop {
            start: 2.0,
            end: 6.0,
        };
        assert_eq!(
            PlaybackLoop::dragged(Some(current), LoopDrag::End, 0.0, 7.0, 8.0).map(|l| l.end),
            Some(7.0)
        );
        assert_eq!(current.wrap(6.0), Some(2.0));
        assert_eq!(current.wrap(5.9), None);
    }
}
