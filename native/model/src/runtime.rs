//! State only the native app keeps between launches (`native-runtime.json`): volume, mute and
//! sidebar width, which Electron keeps in renderer storage, and which onboarding was seen.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RuntimeState {
    pub volume: f64,
    pub muted: bool,
    pub mini_player: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_device: Option<String>,
    /// The version whose onboarding was finished or skipped (`onboarding::ONBOARDING_VERSION`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onboarded: Option<String>,
    /// The app version last seen on launch, used to show the post-update changelog once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen_version: Option<String>,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            volume: 1.0,
            muted: false,
            mini_player: false,
            sidebar_width: None,
            output_device: None,
            onboarded: None,
            last_seen_version: None,
        }
    }
}

impl RuntimeState {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> crate::Result<()> {
        let json = serde_json::to_vec_pretty(self)?;
        playhead_core::artwork::write_atomically(path, &json)?;
        Ok(())
    }

    /// Reads the current file, applies `edit`, and replaces it atomically so independent callers
    /// (playback volume and sidebar width) never clobber each other's fields.
    pub fn update(path: &Path, edit: impl FnOnce(&mut Self)) -> crate::Result<Self> {
        let mut state = Self::load(path);
        edit(&mut state);
        state.save(path)?;
        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_defaults_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("native-runtime.json");
        assert_eq!(RuntimeState::load(&path), RuntimeState::default());
        let state = RuntimeState {
            volume: 0.4,
            muted: true,
            mini_player: true,
            sidebar_width: Some(280.0),
            output_device: Some("USB DAC".into()),
            onboarded: Some("1.0".into()),
            last_seen_version: Some("1.0.0-beta.2".into()),
        };
        state.save(&path).unwrap();
        assert_eq!(RuntimeState::load(&path), state);
    }

    #[test]
    fn update_preserves_other_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("native-runtime.json");
        std::fs::write(&path, r#"{"volume":0.5}"#).unwrap();
        assert!(!RuntimeState::load(&path).mini_player);
        RuntimeState::update(&path, |s| s.mini_player = true).unwrap();
        RuntimeState::update(&path, |s| s.sidebar_width = Some(300.0)).unwrap();
        let loaded = RuntimeState::load(&path);
        assert!(loaded.mini_player);
        assert_eq!(loaded.volume, 0.5);
        assert_eq!(loaded.sidebar_width, Some(300.0));
    }
}
