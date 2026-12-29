use std::collections::BTreeMap;

use playhead_core::dsp::ParametricBand;
use playhead_core::resample::ResamplerQuality;
use serde::{Deserialize, Serialize};

use super::session::SessionSettings;
use crate::records::Extra;

pub const EQ_BAND_COUNT: usize = 10;

/// Loudness normalization mode: per-track or album-preserving ReplayGain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReplayGainMode {
    #[default]
    Track,
    Album,
}

impl ReplayGainMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Track => "Track",
            Self::Album => "Album",
        }
    }
}

/// What double-clicking a track (or pressing Return) does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DoubleClick {
    /// The list from that track on becomes the queue.
    #[default]
    PlayFromHere,
    /// The track plays after the current one.
    PlayNext,
    /// The track goes to the end of the queue.
    AddToQueue,
}

impl DoubleClick {
    pub const ALL: [Self; 3] = [Self::PlayFromHere, Self::PlayNext, Self::AddToQueue];

    pub fn label(self) -> &'static str {
        match self {
            Self::PlayFromHere => "Play",
            Self::PlayNext => "Play next",
            Self::AddToQueue => "Queue",
        }
    }
}

/// Saved parametric EQ + crossfeed profile for a specific audio output device (e.g., headphone DAC).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceEqProfile {
    pub enabled: bool,
    pub preset: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_name: Option<String>,
    #[serde(serialize_with = "crate::records::js_number::num")]
    pub preamp_db: f64,
    #[serde(default)]
    pub bands: Vec<ParametricBand>,
    #[serde(default)]
    pub crossfeed_enabled: bool,
}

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
    /// Native only, like the three below.
    #[serde(default, skip_serializing_if = "is_default")]
    pub general: super::GeneralSettings,
    #[serde(default, skip_serializing_if = "is_default")]
    pub dj: super::DjSettings,
    #[serde(default, skip_serializing_if = "is_default")]
    pub history: super::HistorySettings,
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
            general: super::GeneralSettings::default(),
            dj: super::DjSettings::default(),
            history: super::HistorySettings::default(),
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
    /// Folder names never read, wherever they are ("Samples", "_old"). Native only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ignored_folders: Vec<String>,
    /// A cover.jpg or folder.jpg beside a file stands in when it has no artwork. Native only.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub folder_artwork: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for LibrarySettings {
    fn default() -> Self {
        Self {
            mode: LibraryMode::Library,
            enabled_audio_extensions: [
                ".aac", ".aif", ".aiff", ".dff", ".dsf", ".flac", ".m4a", ".mp3", ".ogg", ".opus",
                ".wav",
            ]
            .map(String::from)
            .to_vec(),
            watch_folders: true,
            rescan_on_launch: false,
            show_subfolders: false,
            ignored_folders: Vec::new(),
            folder_artwork: true,
            extra: Extra::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EqualizerSettings {
    pub enabled: bool,
    /// `flat`, `quiet`, `bass`, `vocal`, `autoeq`, or `custom`.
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
    /// Parametric EQ bands (Peaking, LowShelf, HighShelf, LowPass, HighPass). Native only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bands: Vec<ParametricBand>,
    /// Label of an imported AutoEQ / headphone profile, when active. Native only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_name: Option<String>,
    /// Optional per-output-device EQ profiles keyed by CoreAudio / OS device name. Native only.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub device_profiles: BTreeMap<String, DeviceEqProfile>,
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
            bands: Vec::new(),
            profile_name: None,
            device_profiles: BTreeMap::new(),
            extra: Extra::new(),
        }
    }
}

fn is_zero_f64(value: &f64) -> bool {
    *value == 0.0
}

fn is_false(value: &bool) -> bool {
    !*value
}

pub(super) fn is_true(value: &bool) -> bool {
    *value
}

fn default_true() -> bool {
    true
}

fn is_default_quality(value: &ResamplerQuality) -> bool {
    *value == ResamplerQuality::default()
}

/// Leaves a native-only group out of the file while it is untouched, so Electron's settings
/// round-trip as they were.
fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

fn is_default_double_click(value: &DoubleClick) -> bool {
    *value == DoubleClick::default()
}

fn is_default_rg_mode(value: &ReplayGainMode) -> bool {
    *value == ReplayGainMode::default()
}

/// Start playback at one named marker and/or advance to the next track at another. Native only.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MarkerPlaybackSettings {
    #[serde(default, skip_serializing_if = "is_false")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub start_marker: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub end_marker: String,
}

impl MarkerPlaybackSettings {
    pub fn is_default(&self) -> bool {
        !self.enabled && self.start_marker.is_empty() && self.end_marker.is_empty()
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
    /// Crossfade duration in seconds (`0` = pure gapless). Native only.
    #[serde(
        default,
        skip_serializing_if = "is_zero_f64",
        serialize_with = "crate::records::js_number::num"
    )]
    pub crossfade_seconds: f64,
    /// macOS CoreAudio Exclusive / Hog mode for direct DAC access. Native only.
    #[serde(default, skip_serializing_if = "is_false")]
    pub exclusive_mode: bool,
    /// Automatic DAC hardware sample-rate switching per track. Native only.
    #[serde(default, skip_serializing_if = "is_false")]
    pub auto_sample_rate: bool,
    /// Pre-load local audio files into RAM before playback. Native only.
    #[serde(default, skip_serializing_if = "is_false")]
    pub memory_play: bool,
    /// Send DSD files to a DoP-capable DAC as DoP while exclusive mode holds it. Native only.
    #[serde(default, skip_serializing_if = "is_false")]
    pub dop_output: bool,
    /// Resampler filter precision when conversion is required. Native only.
    #[serde(default, skip_serializing_if = "is_default_quality")]
    pub resampler_quality: ResamplerQuality,
    /// ReplayGain normalization mode (Track vs Album). Native only.
    #[serde(default, skip_serializing_if = "is_default_rg_mode")]
    pub replay_gain_mode: ReplayGainMode,
    /// BS2B headphone crossfeed (Sound panel). Native only.
    #[serde(default, skip_serializing_if = "is_false")]
    pub crossfeed_enabled: bool,
    /// Pause playback automatically when headphones or an external DAC disconnect. Native only.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub auto_pause_on_disconnect: bool,
    /// What double-clicking a track does. Native only.
    #[serde(default, skip_serializing_if = "is_default_double_click")]
    pub double_click: DoubleClick,
    /// Start playback at one named marker and/or advance to the next track at another. Native only.
    #[serde(default, skip_serializing_if = "MarkerPlaybackSettings::is_default")]
    pub marker_playback: MarkerPlaybackSettings,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            seek_step_seconds: 5.0,
            volume_step_percent: 5.0,
            normalize_volume: false,
            remember_track_positions: false,
            restore_last_session: true,
            skip_unavailable_tracks: true,
            volume_boost_enabled: false,
            equalizer: EqualizerSettings::default(),
            playback_rate: 1.0,
            preserve_pitch: true,
            crossfade_seconds: 0.0,
            exclusive_mode: false,
            auto_sample_rate: false,
            memory_play: false,
            dop_output: false,
            resampler_quality: ResamplerQuality::default(),
            replay_gain_mode: ReplayGainMode::default(),
            crossfeed_enabled: false,
            auto_pause_on_disconnect: true,
            double_click: DoubleClick::default(),
            marker_playback: MarkerPlaybackSettings::default(),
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
    #[serde(
        deserialize_with = "super::look::or_default",
        skip_serializing_if = "super::look::is_default"
    )]
    pub tooltip_delay: super::TooltipDelay,
    #[serde(
        deserialize_with = "super::look::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    pub waveform_color: Option<crate::records::MarkerColor>,
    /// Electron's window corner radius. The native app uses the OS's own corners and offers no
    /// setting; the value is kept so the file round-trips for Electron.
    #[serde(serialize_with = "crate::records::js_number::num")]
    pub window_corner_radius: f64,
    /// Auto, Light, Dark or the desktop's own colours. Native only: Electron keeps its own dark look.
    #[serde(
        deserialize_with = "super::look::or_default",
        skip_serializing_if = "super::look::is_default"
    )]
    pub theme: super::ThemePreference,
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
            tooltip_delay: super::TooltipDelay::default(),
            waveform_color: None,
            window_corner_radius: 49.0,
            theme: super::ThemePreference::default(),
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
