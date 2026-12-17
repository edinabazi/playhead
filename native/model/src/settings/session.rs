use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::records::{Extra, SourceType};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    /// Off, then all, then one, as the player's repeat button cycles.
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SidebarGroupId {
    Library,
    Playlists,
    Tags,
    Soundcloud,
}

impl SidebarGroupId {
    pub const DEFAULT_ORDER: [Self; 4] =
        [Self::Library, Self::Playlists, Self::Tags, Self::Soundcloud];
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LevelMeterSettings {
    pub open: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortDirection {
    #[default]
    Asc,
    Desc,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackListSort {
    /// A `TrackColumn` id such as `title` or `albumArtist`.
    pub column: String,
    pub direction: SortDirection,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrackListSettings {
    pub columns: Vec<String>,
    #[serde(skip_serializing_if = "super::app::is_true")]
    pub show_like_button: bool,
    #[serde(skip_serializing_if = "super::app::is_true")]
    pub show_menu_button: bool,
    pub sort: Option<TrackListSort>,
    #[serde(
        skip_serializing_if = "BTreeMap::is_empty",
        serialize_with = "crate::records::js_number::map"
    )]
    pub widths: BTreeMap<String, f64>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for TrackListSettings {
    fn default() -> Self {
        Self {
            columns: vec!["title".into(), "duration".into()],
            show_like_button: true,
            show_menu_button: true,
            sort: None,
            widths: BTreeMap::new(),
            extra: Extra::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub id: String,
    pub track_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueSource {
    #[serde(rename = "type")]
    pub kind: SourceType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlaybackQueue {
    pub items: Vec<QueueItem>,
    pub shuffled_items: Vec<QueueItem>,
    pub active_item_id: Option<String>,
    pub source: Option<QueueSource>,
    pub panel_open: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionSettings {
    pub active_track_id: Option<String>,
    pub selected_track_ids: Vec<String>,
    #[serde(serialize_with = "crate::records::js_number::map")]
    pub track_positions: BTreeMap<String, f64>,
    pub shuffle_enabled: bool,
    pub repeat_mode: RepeatMode,
    pub sidebar_group_order: Vec<SidebarGroupId>,
    pub expanded_folder_paths: Vec<String>,
    pub level_meters: LevelMeterSettings,
    pub track_list: TrackListSettings,
    pub queue: PlaybackQueue,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for SessionSettings {
    fn default() -> Self {
        Self {
            active_track_id: None,
            selected_track_ids: Vec::new(),
            track_positions: BTreeMap::new(),
            shuffle_enabled: false,
            repeat_mode: RepeatMode::Off,
            sidebar_group_order: SidebarGroupId::DEFAULT_ORDER.to_vec(),
            expanded_folder_paths: Vec::new(),
            level_meters: LevelMeterSettings::default(),
            track_list: TrackListSettings::default(),
            queue: PlaybackQueue::default(),
            extra: Extra::new(),
        }
    }
}
