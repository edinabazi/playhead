//! Equalizer presets and edits, ported from `equalizer.ts`.

use crate::settings::{EqualizerSettings, EQ_BAND_COUNT};

pub const BAND_LABELS: [&str; EQ_BAND_COUNT] = [
    "31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
];
pub const GAIN_LIMIT_DB: f64 = 12.0;

pub const PRESETS: [(&str, &str); 5] = [
    ("flat", "Flat"),
    ("quiet", "Quiet listening"),
    ("bass", "Bass boost"),
    ("vocal", "Vocal"),
    ("custom", "Custom"),
];

pub const STRENGTHS: [(&str, &str); 3] = [
    ("light", "Light"),
    ("medium", "Medium"),
    ("strong", "Strong"),
];

// Bass stays while the bands the ear hears best at low levels step back (equal-loudness contours).
const QUIET_GAINS_DB: [f64; EQ_BAND_COUNT] =
    [0.0, 0.0, -1.5, -4.0, -6.0, -7.0, -8.0, -9.0, -6.0, -3.0];
const BASS_GAINS_DB: [f64; EQ_BAND_COUNT] = [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const VOCAL_GAINS_DB: [f64; EQ_BAND_COUNT] = [-2.0, -2.0, -1.0, 1.0, 3.0, 4.0, 4.0, 2.0, 0.0, -1.0];

pub fn clamp_gain(gain_db: f64) -> f64 {
    if !gain_db.is_finite() {
        return 0.0;
    }
    (gain_db.clamp(-GAIN_LIMIT_DB, GAIN_LIMIT_DB) * 2.0).round() / 2.0
}

fn strength_scale(strength: &str) -> f64 {
    match strength {
        "light" => 0.55,
        "strong" => 1.4,
        _ => 1.0,
    }
}

fn normalized(gains: &[f64]) -> Vec<f64> {
    (0..EQ_BAND_COUNT)
        .map(|i| clamp_gain(gains.get(i).copied().unwrap_or(0.0)))
        .collect()
}

pub fn preset_gains(preset: &str, strength: &str, custom: &[f64]) -> Vec<f64> {
    match preset {
        "custom" => normalized(custom),
        "quiet" => QUIET_GAINS_DB
            .iter()
            .map(|gain| clamp_gain(gain * strength_scale(strength)))
            .collect(),
        "bass" => BASS_GAINS_DB.to_vec(),
        "vocal" => VOCAL_GAINS_DB.to_vec(),
        _ => vec![0.0; EQ_BAND_COUNT],
    }
}

pub fn select_preset(settings: &mut EqualizerSettings, preset: &str) {
    settings.preset = preset.to_string();
    settings.preamp_db = if preset == "custom" {
        settings.custom_preamp_db
    } else {
        0.0
    };
    settings.gains_db = preset_gains(preset, &settings.strength, &settings.custom_gains_db);
}

pub fn select_strength(settings: &mut EqualizerSettings, strength: &str) {
    settings.strength = strength.to_string();
    select_preset(settings, "quiet");
}

pub fn set_band(settings: &mut EqualizerSettings, band: usize, gain_db: f64) {
    settings.gains_db = normalized(&settings.gains_db);
    if let Some(slot) = settings.gains_db.get_mut(band) {
        *slot = clamp_gain(gain_db);
    }
    settings.preset = "custom".into();
    settings.custom_gains_db = settings.gains_db.clone();
    settings.custom_preamp_db = settings.preamp_db;
}

pub fn set_preamp(settings: &mut EqualizerSettings, preamp_db: f64) {
    settings.preset = "custom".into();
    settings.preamp_db = clamp_gain(preamp_db);
    settings.custom_preamp_db = settings.preamp_db;
    settings.custom_gains_db = settings.gains_db.clone();
}

/// Preamp and band gains to apply: all zero while the equalizer is off.
pub fn active_gains(settings: &EqualizerSettings) -> (f64, [f64; EQ_BAND_COUNT]) {
    let mut gains = [0.0; EQ_BAND_COUNT];
    if !settings.enabled {
        return (0.0, gains);
    }
    for (slot, gain) in gains.iter_mut().zip(normalized(&settings.gains_db)) {
        *slot = gain;
    }
    (clamp_gain(settings.preamp_db), gains)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_preset_scales_with_strength() {
        let gains = preset_gains("quiet", "light", &[]);
        assert_eq!(gains[7], -5.0);
        let mut settings = EqualizerSettings::default();
        set_band(&mut settings, 0, 13.0);
        assert_eq!(settings.preset, "custom");
        assert_eq!(settings.gains_db[0], 12.0);
        select_preset(&mut settings, "flat");
        assert_eq!(settings.gains_db[0], 0.0);
        select_preset(&mut settings, "custom");
        assert_eq!(settings.gains_db[0], 12.0);
        assert_eq!(active_gains(&settings).1[0], 0.0);
    }
}
