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
///
/// A tagged peak shows the track's headroom, so a quiet track may be raised up to the limiter's
/// ceiling even without volume boost, and never further: raising it never clips or limits.
pub fn replay_gain_for_mode(
    track: &LibraryTrack,
    mode: ReplayGainMode,
    max_gain_db: f64,
) -> Option<f64> {
    let finite = |value: Option<f64>| value.filter(|v| v.is_finite());
    let track_tags = || finite(track.replay_gain_db).map(|db| (db, finite(track.replay_gain_peak)));
    let (replay_gain_db, peak) = match mode {
        ReplayGainMode::Album => finite(track.replay_gain_album_db)
            .map(|db| {
                (
                    db,
                    finite(track.replay_gain_album_peak).or(finite(track.replay_gain_peak)),
                )
            })
            .or_else(track_tags)?,
        ReplayGainMode::Track => track_tags()?,
    };
    let peak = peak.filter(|peak| *peak > 0.0);
    let max_gain_db = if peak.is_some() {
        max_gain_db.max(BOOSTED_MAX_GAIN_DB)
    } else {
        max_gain_db
    };
    let gain = gain(TARGET_LOUDNESS_DB - replay_gain_db, max_gain_db);
    Some(match peak {
        Some(peak) if gain > 1.0 => gain.min((peak_ceiling() / peak).max(1.0)),
        _ => gain,
    })
}

/// The highest sample level a raised track may reach: the output limiter's ceiling.
fn peak_ceiling() -> f64 {
    10_f64.powf(playhead_core::dsp::LIMITER_CEILING_DB / 20.0)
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

    #[test]
    fn a_tagged_peak_lets_quiet_tracks_rise_only_to_the_ceiling() {
        let db = |gain: f64| 20.0 * gain.log10();
        // -6 dB of ReplayGain asked for +6 dB, but a 0.7 peak leaves only ~2.8 dB of headroom.
        let quiet = LibraryTrack {
            replay_gain_db: Some(6.0),
            replay_gain_peak: Some(0.7),
            ..Default::default()
        };
        let raised = replay_gain(&quiet, max_gain_db(false)).unwrap();
        assert!(
            (db(raised * 0.7) - playhead_core::dsp::LIMITER_CEILING_DB).abs() < 1e-9,
            "{}",
            db(raised)
        );
        // Plenty of headroom: the full +6 dB, without volume boost.
        let quieter = LibraryTrack {
            replay_gain_peak: Some(0.25),
            ..quiet.clone()
        };
        assert!((db(replay_gain(&quieter, max_gain_db(false)).unwrap()) - 6.0).abs() < 1e-9);
        // No peak: never raised without boost, as before.
        let untagged = LibraryTrack {
            replay_gain_peak: None,
            ..quiet
        };
        assert_eq!(replay_gain(&untagged, max_gain_db(false)), Some(1.0));
    }
}
