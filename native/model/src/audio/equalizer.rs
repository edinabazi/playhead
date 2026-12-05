//! Parametric Equalizer model, presets, AutoEQ / EqualizerAPO `.txt` import, per-device EQ
//! profiles, and exact composite biquad frequency response calculation.

use playhead_core::dsp::{BiquadCoefficients, FilterType, ParametricBand};
use playhead_core::playback::MAX_PARAMETRIC_BANDS;

use crate::settings::{DeviceEqProfile, EqualizerSettings, EQ_BAND_COUNT};

pub const BAND_LABELS: [&str; EQ_BAND_COUNT] = [
    "31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
];
pub const BAND_FREQUENCIES: [f64; EQ_BAND_COUNT] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
pub const GAIN_LIMIT_DB: f64 = 12.0;
pub const MIN_FREQ_HZ: f64 = 20.0;
pub const MAX_FREQ_HZ: f64 = 20_000.0;
pub const MIN_Q: f64 = 0.25;
pub const MAX_Q: f64 = 12.0;
const DEFAULT_PEAK_Q: f64 = 1.41;
const DEFAULT_SHELF_Q: f64 = 0.71;
const RESPONSE_SAMPLE_RATE: f64 = 48_000.0;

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

// Legacy 10-band curves preserved for Electron compatibility & quiet-listening scaling.
const QUIET_GAINS_DB: [f64; EQ_BAND_COUNT] =
    [0.0, 0.0, -1.5, -4.0, -6.0, -7.0, -8.0, -9.0, -6.0, -3.0];
const BASS_GAINS_DB: [f64; EQ_BAND_COUNT] = [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const VOCAL_GAINS_DB: [f64; EQ_BAND_COUNT] = [-2.0, -2.0, -1.0, 1.0, 3.0, 4.0, 4.0, 2.0, 0.0, -1.0];

pub fn clamp_gain(gain_db: f64) -> f64 {
    if !gain_db.is_finite() {
        return 0.0;
    }
    (gain_db.clamp(-GAIN_LIMIT_DB, GAIN_LIMIT_DB) * 10.0).round() / 10.0
}

pub fn clamp_frequency(hz: f64) -> f64 {
    if !hz.is_finite() {
        return 1000.0;
    }
    hz.clamp(MIN_FREQ_HZ, MAX_FREQ_HZ).round()
}

pub fn clamp_q(q: f64) -> f64 {
    if !q.is_finite() {
        return DEFAULT_PEAK_Q;
    }
    (q.clamp(MIN_Q, MAX_Q) * 100.0).round() / 100.0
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

/// Default 5-band parametric starting layout (Low Shelf + 3 Peaking + High Shelf).
pub fn default_parametric_bands() -> Vec<ParametricBand> {
    vec![
        ParametricBand::low_shelf(80.0, 0.0, DEFAULT_SHELF_Q),
        ParametricBand::peaking(250.0, 0.0, DEFAULT_PEAK_Q),
        ParametricBand::peaking(1000.0, 0.0, DEFAULT_PEAK_Q),
        ParametricBand::peaking(4000.0, 0.0, DEFAULT_PEAK_Q),
        ParametricBand::high_shelf(10_000.0, 0.0, DEFAULT_SHELF_Q),
    ]
}

/// Converts legacy 10-band fixed gains into parametric bands when migrating an existing profile.
pub fn bands_from_legacy_gains(gains: &[f64]) -> Vec<ParametricBand> {
    let any_nonzero = gains.iter().any(|g| g.abs() > 1e-4);
    if !any_nonzero {
        return default_parametric_bands();
    }
    BAND_FREQUENCIES
        .iter()
        .enumerate()
        .filter_map(|(idx, &freq)| {
            let gain = clamp_gain(gains.get(idx).copied().unwrap_or(0.0));
            (gain.abs() > 1e-4).then(|| ParametricBand::peaking(freq, gain, DEFAULT_PEAK_Q))
        })
        .collect()
}

/// Returns the editable parametric bands for `settings`, seeding from presets or legacy gains if empty.
pub fn effective_bands(settings: &EqualizerSettings) -> Vec<ParametricBand> {
    if !settings.bands.is_empty() {
        return settings.bands.clone();
    }
    match settings.preset.as_str() {
        "flat" => default_parametric_bands(),
        "bass" => vec![
            ParametricBand::low_shelf(105.0, 5.5, 0.71),
            ParametricBand::peaking(250.0, 1.5, 1.2),
            ParametricBand::peaking(1000.0, 0.0, DEFAULT_PEAK_Q),
            ParametricBand::peaking(4000.0, 0.0, DEFAULT_PEAK_Q),
            ParametricBand::high_shelf(10_000.0, 0.0, DEFAULT_SHELF_Q),
        ],
        "vocal" => vec![
            ParametricBand::low_shelf(120.0, -2.0, 0.71),
            ParametricBand::peaking(250.0, 0.5, 1.2),
            ParametricBand::peaking(1500.0, 3.5, 1.0),
            ParametricBand::peaking(4000.0, 3.0, 1.2),
            ParametricBand::high_shelf(12_000.0, -1.0, 0.71),
        ],
        "quiet" => {
            let scale = strength_scale(&settings.strength);
            vec![
                ParametricBand::low_shelf(100.0, 0.0, 0.71),
                ParametricBand::peaking(300.0, clamp_gain(-3.5 * scale), 0.9),
                ParametricBand::peaking(1200.0, clamp_gain(-6.5 * scale), 0.8),
                ParametricBand::peaking(4000.0, clamp_gain(-8.5 * scale), 0.9),
                ParametricBand::high_shelf(10_000.0, clamp_gain(-4.0 * scale), 0.71),
            ]
        }
        _ => bands_from_legacy_gains(&settings.gains_db),
    }
}

pub fn ensure_parametric_bands(settings: &mut EqualizerSettings) {
    if settings.bands.is_empty() {
        settings.bands = effective_bands(settings);
    }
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
    settings.profile_name = None;
    settings.preamp_db = if preset == "custom" {
        settings.custom_preamp_db
    } else {
        0.0
    };
    settings.gains_db = preset_gains(preset, &settings.strength, &settings.custom_gains_db);
    if preset != "custom" {
        settings.bands.clear();
        settings.bands = effective_bands(settings);
    } else if settings.bands.is_empty() {
        settings.bands = bands_from_legacy_gains(&settings.custom_gains_db);
    }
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
    settings.profile_name = None;
    settings.custom_gains_db = settings.gains_db.clone();
    settings.custom_preamp_db = settings.preamp_db;
}

/// Edits one parametric band (creating defaults first if needed) and marks the preset `custom`.
pub fn edit_parametric_band(
    settings: &mut EqualizerSettings,
    index: usize,
    edit: impl FnOnce(&mut ParametricBand),
) {
    ensure_parametric_bands(settings);
    if let Some(band) = settings.bands.get_mut(index) {
        edit(band);
        band.frequency = clamp_frequency(band.frequency);
        band.gain_db = clamp_gain(band.gain_db);
        band.q = clamp_q(band.q);
    }
    settings.preset = "custom".into();
    settings.custom_preamp_db = settings.preamp_db;
}

/// Adds a new peaking band (up to `MAX_PARAMETRIC_BANDS`) and returns its index.
pub fn add_parametric_band(settings: &mut EqualizerSettings) -> usize {
    ensure_parametric_bands(settings);
    if settings.bands.len() >= MAX_PARAMETRIC_BANDS {
        return settings.bands.len() - 1;
    }
    // Pick a clean default frequency not already occupied.
    let candidates = [
        60.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 6000.0, 8000.0, 12_000.0,
    ];
    let freq = candidates
        .into_iter()
        .find(|&f| settings.bands.iter().all(|b| (b.frequency - f).abs() > f * 0.25))
        .unwrap_or(1000.0);
    settings
        .bands
        .push(ParametricBand::peaking(freq, 0.0, DEFAULT_PEAK_Q));
    settings.preset = "custom".into();
    settings.bands.len() - 1
}

/// Removes a parametric band by index (keeping at least 1 band so the UI always has a handle).
pub fn remove_parametric_band(settings: &mut EqualizerSettings, index: usize) {
    ensure_parametric_bands(settings);
    if settings.bands.len() > 1 && index < settings.bands.len() {
        settings.bands.remove(index);
        settings.preset = "custom".into();
    }
}

pub fn set_preamp(settings: &mut EqualizerSettings, preamp_db: f64) {
    settings.preset = "custom".into();
    settings.preamp_db = clamp_gain(preamp_db);
    settings.custom_preamp_db = settings.preamp_db;
    settings.custom_gains_db = settings.gains_db.clone();
}

/// Parses an EqualizerAPO / AutoEQ / Oratory1990 / Squiglink parametric EQ `.txt` file.
///
/// Supported directives:
/// - `Preamp: -6.2 dB`
/// - `Filter 1: ON PK Fc 105 Hz Gain 5.5 dB Q 0.71`
/// - Filter types: `PK`/`PEQ` (Peaking), `LS`/`LSC` (Low Shelf), `HS`/`HSC` (High Shelf),
///   `LP`/`LPQ` (Low Pass), `HP`/`HPQ` (High Pass), `OFF` (disabled).
pub fn parse_autoeq_txt(content: &str) -> Result<(f64, Vec<ParametricBand>), String> {
    let mut preamp_db = 0.0f64;
    let mut bands = Vec::new();

    for raw_line in content.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("preamp:") {
            if let Some(val) = line.split(':').nth(1).and_then(first_number) {
                preamp_db = clamp_gain(val);
            }
            continue;
        }
        if !lower.starts_with("filter") {
            continue;
        }
        let Some(spec) = line.split_once(':').map(|(_, rhs)| rhs.trim()) else {
            continue;
        };
        let tokens: Vec<&str> = spec.split_whitespace().collect();
        if tokens.is_empty() {
            continue;
        }
        let mut idx = 0usize;
        let enabled = match tokens[idx].to_ascii_uppercase().as_str() {
            "ON" => {
                idx += 1;
                true
            }
            "OFF" => {
                idx += 1;
                false
            }
            _ => true,
        };
        if idx >= tokens.len() {
            continue;
        }
        let filter_type = match tokens[idx].to_ascii_uppercase().as_str() {
            "PK" | "PEQ" | "PEAKING" => FilterType::Peaking,
            "LS" | "LSC" | "LSQ" | "LOWSHELF" => FilterType::LowShelf,
            "HS" | "HSC" | "HSQ" | "HIGHSHELF" => FilterType::HighShelf,
            "LP" | "LPQ" | "LOWPASS" => FilterType::LowPass,
            "HP" | "HPQ" | "HIGHPASS" => FilterType::HighPass,
            "NONE" => continue,
            _ => continue,
        };
        idx += 1;

        let mut frequency: Option<f64> = None;
        let mut gain_db = 0.0f64;
        let mut q = match filter_type {
            FilterType::LowShelf | FilterType::HighShelf => DEFAULT_SHELF_Q,
            _ => DEFAULT_PEAK_Q,
        };

        while idx < tokens.len() {
            match tokens[idx].to_ascii_uppercase().as_str() {
                "FC" => {
                    if let Some(val) = tokens.get(idx + 1).and_then(|s| parse_num(s)) {
                        frequency = Some(clamp_frequency(val));
                        idx += 2;
                        if tokens
                            .get(idx)
                            .is_some_and(|u| u.eq_ignore_ascii_case("hz"))
                        {
                            idx += 1;
                        }
                        continue;
                    }
                }
                "GAIN" => {
                    if let Some(val) = tokens.get(idx + 1).and_then(|s| parse_num(s)) {
                        gain_db = clamp_gain(val);
                        idx += 2;
                        if tokens
                            .get(idx)
                            .is_some_and(|u| u.eq_ignore_ascii_case("db"))
                        {
                            idx += 1;
                        }
                        continue;
                    }
                }
                "Q" => {
                    if let Some(val) = tokens.get(idx + 1).and_then(|s| parse_num(s)) {
                        q = clamp_q(val);
                        idx += 2;
                        continue;
                    }
                }
                _ => {}
            }
            idx += 1;
        }

        if let Some(freq) = frequency {
            bands.push(ParametricBand {
                enabled,
                filter_type,
                frequency: freq,
                gain_db,
                q,
            });
            if bands.len() >= MAX_PARAMETRIC_BANDS {
                break;
            }
        }
    }

    if bands.is_empty() {
        return Err("No valid parametric EQ filters found in file.".into());
    }
    Ok((preamp_db, bands))
}

/// Applies an imported AutoEQ profile to `settings` and turns the equalizer on.
pub fn apply_autoeq_profile(
    settings: &mut EqualizerSettings,
    name: String,
    preamp_db: f64,
    bands: Vec<ParametricBand>,
) {
    settings.enabled = true;
    settings.preset = "autoeq".into();
    settings.profile_name = Some(name);
    settings.preamp_db = clamp_gain(preamp_db);
    settings.custom_preamp_db = settings.preamp_db;
    settings.bands = bands;
}

/// Captures the current equalizer + crossfeed settings into a per-device profile map.
pub fn save_device_profile(
    settings: &mut EqualizerSettings,
    device_key: &str,
    crossfeed_enabled: bool,
) {
    let bands = effective_bands(settings);
    settings.device_profiles.insert(
        device_key.to_string(),
        DeviceEqProfile {
            enabled: settings.enabled,
            preset: settings.preset.clone(),
            profile_name: settings.profile_name.clone(),
            preamp_db: settings.preamp_db,
            bands,
            crossfeed_enabled,
        },
    );
}

/// Applies a saved per-device EQ profile if one exists for `device_key`. Returns `Some(crossfeed)`.
pub fn load_device_profile(settings: &mut EqualizerSettings, device_key: &str) -> Option<bool> {
    let profile = settings.device_profiles.get(device_key)?.clone();
    settings.enabled = profile.enabled;
    settings.preset = profile.preset;
    settings.profile_name = profile.profile_name;
    settings.preamp_db = clamp_gain(profile.preamp_db);
    settings.bands = profile.bands;
    Some(profile.crossfeed_enabled)
}

fn parse_num(token: &str) -> Option<f64> {
    token.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite())
}

fn first_number(s: &str) -> Option<f64> {
    s.split_whitespace().find_map(parse_num)
}

/// Preamp and legacy 10-band gains to apply (used for backwards-compat & Electron sync).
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

/// Active preamp and parametric bands to send to the core DSP engine.
pub fn active_parametric(settings: &EqualizerSettings) -> (f64, Vec<ParametricBand>) {
    if !settings.enabled {
        return (0.0, Vec::new());
    }
    (clamp_gain(settings.preamp_db), effective_bands(settings))
}

/// Exact composite frequency response (in dB) at `frequency` Hz for drawing the live EQ curve.
pub fn response_db(settings: &EqualizerSettings, frequency: f64) -> f64 {
    if !settings.enabled {
        return 0.0;
    }
    let (preamp, bands) = active_parametric(settings);
    bands.iter().fold(preamp, |total, band| {
        if !band.is_active() {
            return total;
        }
        let coeffs = BiquadCoefficients::from_parametric(band, RESPONSE_SAMPLE_RATE);
        total + coeffs.magnitude_db(frequency, RESPONSE_SAMPLE_RATE)
    })
}

/// Formats a frequency cleanly for compact labels (`80`, `1.2k`, `10k`).
pub fn format_frequency(hz: f64) -> String {
    if hz >= 1000.0 {
        let khz = hz / 1000.0;
        if (khz - khz.round()).abs() < 0.05 {
            format!("{}k", khz.round() as u32)
        } else {
            format!("{khz:.1}k")
        }
    } else {
        format!("{}", hz.round() as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_peaks_at_a_boosted_parametric_band() {
        let mut settings = EqualizerSettings {
            enabled: true,
            ..EqualizerSettings::default()
        };
        ensure_parametric_bands(&mut settings);
        // Band 2 in default_parametric_bands is 1000 Hz peaking.
        edit_parametric_band(&mut settings, 2, |b| b.gain_db = 6.0);
        assert!((response_db(&settings, 1000.0) - 6.0).abs() < 0.15);
        assert!(response_db(&settings, 31.0).abs() < 0.5);
        settings.enabled = false;
        assert_eq!(response_db(&settings, 1000.0), 0.0);
    }

    #[test]
    fn parses_real_world_autoeq_oratory1990_txt() {
        let txt = r#"
# Sennheiser HD 650 (Oratory1990)
Preamp: -6.2 dB
Filter 1: ON LSC Fc 105 Hz Gain 5.5 dB Q 0.71
Filter 2: ON PK Fc 220 Hz Gain -2.3 dB Q 0.80
Filter 3: OFF PK Fc 1000 Hz Gain 3.0 dB Q 1.41
Filter 4: ON HSC Fc 10000 Hz Gain 2.0 dB Q 0.71
"#;
        let (preamp, bands) = parse_autoeq_txt(txt).unwrap();
        assert_eq!(preamp, -6.2);
        assert_eq!(bands.len(), 4);
        assert_eq!(bands[0].filter_type, FilterType::LowShelf);
        assert!(bands[0].enabled);
        assert_eq!(bands[0].frequency, 105.0);
        assert_eq!(bands[0].gain_db, 5.5);
        assert_eq!(bands[0].q, 0.71);
        assert_eq!(bands[1].filter_type, FilterType::Peaking);
        assert!(!bands[2].enabled);
        assert_eq!(bands[3].filter_type, FilterType::HighShelf);
    }

    #[test]
    fn per_device_profiles_save_and_restore() {
        let mut settings = EqualizerSettings {
            enabled: true,
            ..Default::default()
        };
        apply_autoeq_profile(
            &mut settings,
            "HD 650".into(),
            -5.0,
            vec![ParametricBand::low_shelf(105.0, 5.0, 0.71)],
        );
        save_device_profile(&mut settings, "USB DAC", true);

        select_preset(&mut settings, "flat");
        settings.enabled = false;
        assert_eq!(settings.bands.len(), 5);

        let cf = load_device_profile(&mut settings, "USB DAC");
        assert_eq!(cf, Some(true));
        assert!(settings.enabled);
        assert_eq!(settings.profile_name.as_deref(), Some("HD 650"));
        assert_eq!(settings.preamp_db, -5.0);
        assert_eq!(settings.bands.len(), 1);
    }

    #[test]
    fn quiet_preset_scales_with_strength() {
        let gains = preset_gains("quiet", "light", &[]);
        assert!((gains[7] - (-5.0)).abs() <= 0.15);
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
