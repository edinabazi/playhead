//! How Playhead runs (the menu bar, closing the window, the mini player) and what it keeps
//! of what you play.

use serde::{Deserialize, Serialize};

use crate::records::Extra;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GeneralSettings {
    /// The player in the menu bar.
    pub menu_bar_icon: bool,
    /// Closing the window hides it and the music keeps going; off, closing quits.
    pub keep_playing_on_close: bool,
    /// The mini player floats above other windows.
    pub mini_player_on_top: bool,
    /// Opt-in to beta prerelease updates (shared with Electron 0.4.1 via `general.betaUpdates`).
    #[serde(default)]
    pub beta_updates: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            menu_bar_icon: true,
            keep_playing_on_close: true,
            mini_player_on_top: false,
            beta_updates: false,
            extra: Extra::new(),
        }
    }
}

/// When a play goes into Recently Played.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayCounts {
    /// After 30 seconds, or halfway through a track shorter than a minute.
    #[default]
    #[serde(rename = "after-30-seconds")]
    After30Seconds,
    Halfway,
    NearTheEnd,
}

impl PlayCounts {
    pub const ALL: [Self; 3] = [Self::After30Seconds, Self::Halfway, Self::NearTheEnd];

    pub fn label(self) -> &'static str {
        match self {
            Self::After30Seconds => "30 seconds",
            Self::Halfway => "Halfway",
            Self::NearTheEnd => "Near the end",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HistorySettings {
    /// Plays go into Recently Played.
    pub enabled: bool,
    pub counts: PlayCounts,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for HistorySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            counts: PlayCounts::default(),
            extra: Extra::new(),
        }
    }
}
