//! State only the native app keeps between launches (`native-runtime.json`): volume and mute,
//! which Electron keeps in renderer storage.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RuntimeState {
    pub volume: f64,
    pub muted: bool,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            volume: 1.0,
            muted: false,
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
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(self)?)?;
        Ok(())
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
        };
        state.save(&path).unwrap();
        assert_eq!(RuntimeState::load(&path), state);
    }
}
