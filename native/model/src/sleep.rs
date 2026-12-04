//! The sleep timer (`SleepTimerButton.tsx`): stop after some minutes or at the end of the track.

use std::time::{Duration, Instant};

pub const MINUTE_OPTIONS: [u64; 5] = [15, 30, 45, 60, 90];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SleepTimer {
    Until(Instant),
    EndOfTrack,
}

impl SleepTimer {
    pub fn minutes(minutes: u64, now: Instant) -> Self {
        Self::Until(now + Duration::from_secs(minutes * 60))
    }

    /// Whole minutes left, never below one while it runs.
    pub fn remaining_minutes(self, now: Instant) -> Option<u64> {
        match self {
            Self::Until(end) => Some(
                end.saturating_duration_since(now)
                    .as_secs()
                    .div_ceil(60)
                    .max(1),
            ),
            Self::EndOfTrack => None,
        }
    }

    pub fn is_due(self, now: Instant) -> bool {
        matches!(self, Self::Until(end) if now >= end)
    }
}

/// The button's tooltip.
pub fn label(timer: Option<SleepTimer>, now: Instant) -> String {
    match timer {
        Some(timer @ SleepTimer::Until(_)) => {
            format!("Sleep in {} min", timer.remaining_minutes(now).unwrap_or(1))
        }
        Some(SleepTimer::EndOfTrack) => "Sleep after this track".to_string(),
        None => "Sleep timer".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_down_in_whole_minutes() {
        let now = Instant::now();
        let timer = SleepTimer::minutes(15, now);
        assert_eq!(
            timer.remaining_minutes(now + Duration::from_secs(61)),
            Some(14)
        );
        assert_eq!(label(Some(timer), now), "Sleep in 15 min");
        assert!(timer.is_due(now + Duration::from_secs(900)));
        assert_eq!(label(None, now), "Sleep timer");
    }
}
