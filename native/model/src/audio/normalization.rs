//! Loudness normalisation gain (`getLoudnessNormalizationGain` and
//! `getReplayGainNormalizationGain` in `audio-analysis.ts` and `volume-normalization.ts`).

use crate::records::LibraryTrack;
use crate::settings::ReplayGainMode;

/// Tracks are brought towards -18 LUFS, the ReplayGain 2 reference.
pub const TARGET_LOUDNESS_DB: f64 = -18.0;
const MIN_GAIN_DB: f64 = -12.0;
const MAX_GAIN_DB: f64 = 0.0;
/// With volume boost on, quiet tracks may be raised by up to this much.
const BOOSTED_MAX_GAIN_DB: f64 = 6.0;

/// How far normalisation may raise a track: not at all, unless volume boost is on.
pub fn max_gain_db(volume_boost: bool) -> f64 {
    if volume_boost {
        BOOSTED_MAX_GAIN_DB
    } else {
        MAX_GAIN_DB
    }
}

/// The linear gain that brings a track measured at `loudness_db` to the target.
pub fn gain(loudness_db: f64, max_gain_db: f64) -> f64 {
    if !loudness_db.is_finite() {
        return 1.0;
    }
    let gain_db = (TARGET_LOUDNESS_DB - loudness_db).clamp(MIN_GAIN_DB, max_gain_db);
    10_f64.powf(gain_db / 20.0)
}

/// A tagged ReplayGain stands in for measured loudness, so the file never needs decoding.
pub fn replay_gain(track: &LibraryTrack, max_gain_db: f64) -> Option<f64> {
    replay_gain_for_mode(track, ReplayGainMode::Track, max_gain_db)
}

/// Selects either the album or track ReplayGain tag according to `mode`, falling back to track
/// ReplayGain when album tags are absent.
pub fn replay_gain_for_mode(
    track: &LibraryTrack,
    mode: ReplayGainMode,
    max_gain_db: f64,
) -> Option<f64> {
    let replay_gain_db = match mode {
        ReplayGainMode::Album => track
            .replay_gain_album_db
            .filter(|db| db.is_finite())
            .or_else(|| track.replay_gain_db.filter(|db| db.is_finite()))?,
        ReplayGainMode::Track => track.replay_gain_db.filter(|db| db.is_finite())?,
    };
    Some(gain(TARGET_LOUDNESS_DB - replay_gain_db, max_gain_db))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loud_tracks_are_lowered_and_quiet_ones_only_with_boost() {
        assert!((gain(-12.0, max_gain_db(false)) - 10_f64.powf(-6.0 / 20.0)).abs() < 1e-9);
        assert_eq!(gain(-24.0, max_gain_db(false)), 1.0);
        assert!((gain(-24.0, max_gain_db(true)) - 10_f64.powf(6.0 / 20.0)).abs() < 1e-9);
        assert!((gain(0.0, 0.0) - 10_f64.powf(-12.0 / 20.0)).abs() < 1e-9);
        let track = LibraryTrack {
            replay_gain_db: Some(-6.0),
            ..Default::default()
        };
        assert!((replay_gain(&track, 0.0).unwrap_or(0.0) - 10_f64.powf(-6.0 / 20.0)).abs() < 1e-9);

        let album_track = LibraryTrack {
            replay_gain_db: Some(-8.0),
            replay_gain_album_db: Some(-4.0),
            ..Default::default()
        };
        assert!(
            (replay_gain_for_mode(&album_track, ReplayGainMode::Album, 0.0).unwrap()
                - 10_f64.powf(-4.0 / 20.0))
            .abs()
                < 1e-9
        );
        assert!(
            (replay_gain_for_mode(&album_track, ReplayGainMode::Track, 0.0).unwrap()
                - 10_f64.powf(-8.0 / 20.0))
            .abs()
                < 1e-9
        );
    }
}
