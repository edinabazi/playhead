//! Volume above 100% and loudness normalisation, ported from `playback-volume.ts` and
//! `volume-normalization.ts`.

/// Highest volume with boost on (200%).
pub const BOOSTED_MAX: f64 = 2.0;
/// Normalisation aims every track at this loudness (ReplayGain 2 uses the same).
pub const TARGET_LOUDNESS_DB: f64 = -18.0;
const MIN_GAIN_DB: f64 = -12.0;
const MAX_GAIN_DB: f64 = 0.0;
/// With boost on, quiet tracks may be raised this much.
pub const BOOSTED_MAX_GAIN_DB: f64 = 6.0;

/// Gain that brings `loudness_db` to the target, limited to -12..max dB.
pub fn loudness_gain(loudness_db: f64, boosted: bool) -> f64 {
    if !loudness_db.is_finite() {
        return 1.0;
    }
    let max = if boosted {
        BOOSTED_MAX_GAIN_DB
    } else {
        MAX_GAIN_DB
    };
    let gain_db = (TARGET_LOUDNESS_DB - loudness_db).clamp(MIN_GAIN_DB, max);
    10f64.powf(gain_db / 20.0)
}

/// Gain from a ReplayGain track tag, which stands in for measured loudness.
pub fn replay_gain(replay_gain_db: Option<f64>, boosted: bool) -> Option<f64> {
    let db = replay_gain_db.filter(|db| db.is_finite())?;
    Some(loudness_gain(TARGET_LOUDNESS_DB - db, boosted))
}

/// What the engine gets for a user volume and a normalisation gain: the element volume (0..=1)
/// and the boost gain applied after it (>= 1). Without volume boost, only normalisation can take
/// it past 1: a gain over 1 comes from a track whose peak leaves that much headroom.
pub fn output(base_volume: f64, normalization_gain: f64, boost_enabled: bool) -> (f64, f64) {
    let normalization_gain = normalization_gain.clamp(0.25, BOOSTED_MAX);
    let max = if boost_enabled {
        BOOSTED_MAX
    } else {
        normalization_gain.max(1.0)
    };
    let volume = (base_volume * normalization_gain).clamp(0.0, max);
    (volume.min(1.0), volume.max(1.0))
}

pub fn clamp_base(volume: f64, boost_enabled: bool) -> f64 {
    let max = if boost_enabled { BOOSTED_MAX } else { 1.0 };
    if volume.is_finite() {
        volume.clamp(0.0, max)
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_volume_into_element_and_boost() {
        assert_eq!(output(1.5, 1.0, true), (1.0, 1.5));
        assert_eq!(output(1.5, 1.0, false), (1.0, 1.0));
        assert_eq!(output(0.5, 1.0, false), (0.5, 1.0));
        assert_eq!(output(1.0, 1.4, false), (1.0, 1.4));
        assert_eq!(output(0.5, 1.4, false), (0.7, 1.0));
        assert!((loudness_gain(-12.0, false) - 0.501).abs() < 0.01);
        assert_eq!(loudness_gain(-30.0, false), 1.0);
        assert_eq!(replay_gain(None, false), None);
    }
}
