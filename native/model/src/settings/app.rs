use serde::{Deserialize, Serialize};

use super::session::SessionSettings;
use crate::records::Extra;

pub const EQ_BAND_COUNT: usize = 10;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default)]
    pub library: LibrarySettings,
    #[serde(default)]
    pub playback: PlaybackSettings,
    #[serde(default)]
    pub appearance: AppearanceSettings,
    #[serde(default = "ToggleSettings::on")]
    pub telemetry: ToggleSettings,
    #[serde(default)]
    pub lastfm: LastfmSettings,
    #[serde(default)]
    pub soundcloud: SoundCloudSettings,
    #[serde(default)]
    pub discord: ToggleSettings,
    #[serde(default)]
    pub session: SessionSettings,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            library: LibrarySettings::default(),
            playback: PlaybackSettings::default(),
            appearance: AppearanceSettings::default(),
            telemetry: ToggleSettings::on(),
            lastfm: LastfmSettings::default(),
            soundcloud: SoundCloudSettings::default(),
            discord: ToggleSettings::default(),
            session: SessionSettings::default(),
            extra: Extra::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LibraryMode {
    Folder,
    #[default]
    Library,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LibrarySettings {
    pub mode: LibraryMode,
    pub enabled_audio_extensions: Vec<String>,
    pub watch_folders: bool,
    pub rescan_on_launch: bool,
    pub show_subfolders: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for LibrarySettings {
    fn default() -> Self {
        Self {
            mode: LibraryMode::Library,
            enabled_audio_extensions: [
                ".aac", ".aif", ".aiff", ".flac", ".m4a", ".mp3", ".ogg", ".opus", ".wav",
            ]
            .map(String::from)
            .to_vec(),
            watch_folders: true,
            rescan_on_launch: false,
            show_subfolders: false,
            extra: Extra::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EqualizerSettings {
    pub enabled: bool,
    /// `flat`, `quiet`, `bass`, `vocal` or `custom`.
    pub preset: String,
    /// `light`, `medium` or `strong` (quiet listening).
    pub strength: String,
    #[serde(serialize_with = "crate::records::js_number::num")]
    pub preamp_db: f64,
    #[serde(serialize_with = "crate::records::js_number::vec")]
    pub gains_db: Vec<f64>,
    #[serde(serialize_with = "crate::records::js_number::vec")]
    pub custom_gains_db: Vec<f64>,
    #[serde(serialize_with = "crate::records::js_number::num")]
    pub custom_preamp_db: f64,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for EqualizerSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: "flat".into(),
            strength: "medium".into(),
            preamp_db: 0.0,
            gains_db: vec![0.0; EQ_BAND_COUNT],
            custom_gains_db: vec![0.0; EQ_BAND_COUNT],
            custom_preamp_db: 0.0,
            extra: Extra::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlaybackSettings {
    #[serde(serialize_with = "crate::records::js_number::num")]
    pub seek_step_seconds: f64,
    #[serde(serialize_with = "crate::records::js_number::num")]
    pub volume_step_percent: f64,
    pub normalize_volume: bool,
    pub remember_track_positions: bool,
    pub restore_last_session: bool,
    pub skip_unavailable_tracks: bool,
    pub volume_boost_enabled: bool,
    pub equalizer: EqualizerSettings,
    #[serde(serialize_with = "crate::records::js_number::num")]
    pub playback_rate: f64,
    pub preserve_pitch: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            seek_step_seconds: 5.0,
            volume_step_percent: 5.0,
            normalize_volume: false,
            remember_track_positions: true,
            restore_last_session: true,
            skip_unavailable_tracks: true,
            volume_boost_enabled: false,
            equalizer: EqualizerSettings::default(),
            playback_rate: 1.0,
            preserve_pitch: true,
            extra: Extra::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppearanceSettings {
    #[serde(serialize_with = "crate::records::js_number::num")]
    pub app_transparency: f64,
    pub reduce_motion: bool,
    /// Electron's window corner radius. The native app uses the OS's own corners and offers no
    /// setting; the value is kept so the file round-trips for Electron.
    #[serde(serialize_with = "crate::records::js_number::num")]
    pub window_corner_radius: f64,
    /// Auto, Light or Dark. Native only: Electron keeps its own dark look.
    #[serde(
        deserialize_with = "super::look::or_default",
        skip_serializing_if = "super::look::is_default"
    )]
    pub theme: super::ThemePreference,
    /// Player on top or floating over the list. Native only.
    #[serde(
        deserialize_with = "super::look::or_default",
        skip_serializing_if = "super::look::is_default"
    )]
    pub layout: super::PlayerLayout,
    /// Which of Lyrics, the equalizer and the level meters the player offers. Native only.
    #[serde(
        rename = "playerTools",
        deserialize_with = "super::look::or_default",
        skip_serializing_if = "super::look::is_default"
    )]
    pub tools: super::PlayerTools,
    #[serde(flatten)]
    pub extra: Extra,
}

impl AppSettings {
    /// The playback settings the audio follows, with the player's tools applied (an equalizer
    /// turned off in Settings is bypassed).
    pub fn sound(&self) -> PlaybackSettings {
        self.appearance.tools.sound(&self.playback)
    }

    /// Whether the level meters show: opened from the player, and offered in Settings.
    pub fn level_meters_shown(&self) -> bool {
        self.appearance.tools.level_meters && self.session.level_meters.open
    }
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            app_transparency: 95.0,
            reduce_motion: false,
            window_corner_radius: 49.0,
            theme: super::ThemePreference::default(),
            layout: super::PlayerLayout::default(),
            tools: super::PlayerTools::default(),
            extra: Extra::new(),
        }
    }
}

/// Settings that are only an on/off switch (`telemetry`, `discord`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ToggleSettings {
    pub enabled: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

impl ToggleSettings {
    pub fn on() -> Self {
        Self {
            enabled: true,
            extra: Extra::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LastfmSettings {
    pub scrobbling_enabled: bool,
    pub love_sync_enabled: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for LastfmSettings {
    fn default() -> Self {
        Self {
            scrobbling_enabled: true,
            love_sync_enabled: false,
            extra: Extra::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SoundCloudSettings {
    pub enabled: bool,
    pub visible_collections: Vec<String>,
    pub like_sync_enabled: bool,
    pub station_enabled: bool,
    pub comments_enabled: bool,
    pub comment_popups_enabled: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for SoundCloudSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            visible_collections: vec!["playlists".into()],
            like_sync_enabled: false,
            station_enabled: false,
            comments_enabled: true,
            comment_popups_enabled: true,
            extra: Extra::new(),
        }
    }
}
