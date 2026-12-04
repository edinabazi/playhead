//! How the app looks: its theme and where the player sits. Both are new in the native app, so
//! Electron neither reads nor writes them; an unknown value (a hand edit, a later version) falls
//! back to the default instead of failing the whole settings file.

use serde::{Deserialize, Deserializer, Serialize};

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
            Self::Auto if system_is_dark => Appearance::Dark,
            Self::Auto => Appearance::Light,
        }
    }
}

/// Where the player sits in the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerLayout {
    /// The player opens the page, above the track list.
    #[default]
    Top,
    /// The track list fills the page and the player floats over its bottom edge.
    Floating,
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

    #[test]
    fn auto_follows_the_system() {
        assert_eq!(ThemePreference::Auto.resolve(true), Appearance::Dark);
        assert_eq!(ThemePreference::Auto.resolve(false), Appearance::Light);
        assert_eq!(ThemePreference::Light.resolve(true), Appearance::Light);
        assert_eq!(ThemePreference::Dark.resolve(false), Appearance::Dark);
    }

    #[derive(Deserialize)]
    struct Probe {
        #[serde(default, deserialize_with = "or_default")]
        theme: ThemePreference,
        #[serde(default, deserialize_with = "or_default")]
        layout: PlayerLayout,
    }

    #[test]
    fn unknown_values_fall_back_to_the_defaults() {
        let probe: Probe = serde_json::from_str(r#"{"theme":"sepia","layout":null}"#).unwrap();
        assert_eq!(probe.theme, ThemePreference::Dark);
        assert_eq!(probe.layout, PlayerLayout::Top);
        let probe: Probe = serde_json::from_str(r#"{"theme":"auto","layout":"floating"}"#).unwrap();
        assert_eq!(probe.theme, ThemePreference::Auto);
        assert_eq!(probe.layout, PlayerLayout::Floating);
    }
}
