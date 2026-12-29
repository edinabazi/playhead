//! Native appearance preferences. Unknown values fall back to defaults so the rest of the
//! settings file still loads.

use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize};

use crate::records::MarkerColor;

/// Default keeps each control's original hover time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TooltipDelay {
    #[default]
    Default,
    Medium,
    Long,
}

impl TooltipDelay {
    pub const ALL: [Self; 3] = [Self::Default, Self::Medium, Self::Long];

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Medium => "0.75 s",
            Self::Long => "1 s",
        }
    }

    pub fn duration(self) -> Option<Duration> {
        match self {
            Self::Default => None,
            Self::Medium => Some(Duration::from_millis(750)),
            Self::Long => Some(Duration::from_secs(1)),
        }
    }
}

/// What the played part of the waveform is drawn in, when it is not the theme's own color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WaveformColor {
    /// The main color of the playing track's cover.
    Cover,
    /// Saved as the color's name alone, as 1.0.6 did.
    #[serde(untagged)]
    Fixed(MarkerColor),
}

/// The theme the person picked in Settings › Appearance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    /// Follow the system's appearance.
    Auto,
    Light,
    /// Dark is the design system's first theme and the default.
    #[default]
    Dark,
    /// The colours the desktop offers (`playhead_core::desktop_colors`). Without any it is Auto.
    Desktop,
}

impl ThemePreference {
    /// Playhead's own themes, in the order Settings offers them.
    pub const OWN: [Self; 3] = [Self::Auto, Self::Light, Self::Dark];

    /// The themes to choose from, with the desktop's last when there is one to choose.
    pub fn offered(desktop: bool) -> Vec<Self> {
        let mut themes = Self::OWN.to_vec();
        if desktop {
            themes.push(Self::Desktop);
        }
        themes
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::Desktop => "Desktop",
        }
    }
}

/// The theme the app draws in once a preference meets the system's appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Dark,
    Light,
}

impl ThemePreference {
    pub fn resolve(self, system_is_dark: bool) -> Appearance {
        match self {
            Self::Dark => Appearance::Dark,
            Self::Light => Appearance::Light,
            Self::Auto | Self::Desktop if system_is_dark => Appearance::Dark,
            Self::Auto | Self::Desktop => Appearance::Light,
        }
    }
}

/// Reads a value, falling back to its default when it is missing, null or not one we know.
pub(crate) fn or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + serde::de::DeserializeOwned,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// Leaves a setting out of the file while it is at its default, so a settings file Electron wrote
/// saves back byte for byte.
pub(crate) fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::AppearanceSettings;

    #[test]
    fn player_display_overrides_round_trip_without_changing_old_defaults() {
        use crate::settings::AppSettings;
        let mut settings = AppSettings::default();
        let original = serde_json::to_value(&settings).unwrap();
        assert!(original["appearance"].get("waveformColor").is_none());
        assert!(original["dj"].get("keepBitrateAndBpm").is_none());
        settings.appearance.waveform_color = Some(WaveformColor::Fixed(MarkerColor::Cyan));
        settings.dj.keep_bitrate_and_bpm = true;
        let mut saved = serde_json::to_value(&settings).unwrap();
        let loaded: AppSettings = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(saved["appearance"]["waveformColor"], "cyan");
        assert_eq!(
            loaded.appearance.waveform_color,
            Some(WaveformColor::Fixed(MarkerColor::Cyan))
        );
        assert!(loaded.dj.keep_bitrate_and_bpm);
        saved["appearance"]["waveformColor"] = "cover".into();
        let loaded: AppSettings = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(loaded.appearance.waveform_color, Some(WaveformColor::Cover));
        assert_eq!(serde_json::to_value(&loaded).unwrap(), saved);
        saved["appearance"]["waveformColor"] = "unknown".into();
        let loaded: AppSettings = serde_json::from_value(saved).unwrap();
        assert_eq!(loaded.appearance.waveform_color, None);
        assert!(loaded.dj.keep_bitrate_and_bpm);
    }

    #[test]
    fn tooltip_delay_preserves_defaults_and_round_trips_overrides() {
        let mut settings: AppearanceSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.tooltip_delay.duration(), None);
        assert!(serde_json::to_value(&settings)
            .unwrap()
            .get("tooltipDelay")
            .is_none());
        for (delay, ms) in [(TooltipDelay::Medium, 750), (TooltipDelay::Long, 1000)] {
            settings.tooltip_delay = delay;
            let saved = serde_json::to_value(&settings).unwrap();
            let loaded: AppearanceSettings = serde_json::from_value(saved).unwrap();
            assert_eq!(
                loaded.tooltip_delay.duration(),
                Some(Duration::from_millis(ms))
            );
        }
        let unknown: AppearanceSettings =
            serde_json::from_str(r#"{"tooltipDelay":"unknown","reduceMotion":true}"#).unwrap();
        assert_eq!(unknown.tooltip_delay, TooltipDelay::Default);
        assert!(unknown.reduce_motion);
    }

    #[test]
    fn auto_follows_the_system() {
        assert_eq!(ThemePreference::Auto.resolve(true), Appearance::Dark);
        assert_eq!(ThemePreference::Auto.resolve(false), Appearance::Light);
        assert_eq!(ThemePreference::Light.resolve(true), Appearance::Light);
        assert_eq!(ThemePreference::Dark.resolve(false), Appearance::Dark);
    }

    #[test]
    fn the_desktop_is_offered_last_and_falls_back_to_auto() {
        assert_eq!(ThemePreference::offered(false), ThemePreference::OWN);
        assert_eq!(ThemePreference::offered(true)[..3], ThemePreference::OWN);
        assert_eq!(ThemePreference::offered(true)[3], ThemePreference::Desktop);
        for dark in [true, false] {
            assert_eq!(
                ThemePreference::Desktop.resolve(dark),
                ThemePreference::Auto.resolve(dark)
            );
        }
        let probe: Probe = serde_json::from_str(r#"{"theme":"desktop"}"#).unwrap();
        assert_eq!(probe.theme, ThemePreference::Desktop);
    }

    #[derive(Deserialize)]
    struct Probe {
        #[serde(default, deserialize_with = "or_default")]
        theme: ThemePreference,
    }

    #[test]
    fn unknown_values_fall_back_to_the_defaults() {
        let probe: Probe = serde_json::from_str(r#"{"theme":"sepia"}"#).unwrap();
        assert_eq!(probe.theme, ThemePreference::Dark);
        let probe: Probe = serde_json::from_str(r#"{"theme":null}"#).unwrap();
        assert_eq!(probe.theme, ThemePreference::Dark);
    }
}
