//! Everything in `LibraryState` except the tracks, which stay in SQLite and are paged in.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::records::{
    Extra, LibraryFolder, LibraryPlaylist, LibraryTag, SelectedSource, SmartPlaylist, TrackMarker,
};
use crate::settings::AppSettings;

/// A top-level `LibraryState` key, stored as one row of the `state` table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShellKey {
    Folders,
    Playlists,
    Tags,
    FavoriteTrackIds,
    TrackMarkers,
    SmartPlaylists,
    TrackKeys,
    SelectedSource,
    Settings,
}

impl ShellKey {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Folders => "folders",
            Self::Playlists => "playlists",
            Self::Tags => "tags",
            Self::FavoriteTrackIds => "favoriteTrackIds",
            Self::TrackMarkers => "trackMarkers",
            Self::SmartPlaylists => "smartPlaylists",
            Self::TrackKeys => "trackKeys",
            Self::SelectedSource => "selectedSource",
            Self::Settings => "settings",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryShell {
    #[serde(default, deserialize_with = "null_default")]
    pub folders: Vec<LibraryFolder>,
    #[serde(default, deserialize_with = "null_default")]
    pub playlists: Vec<LibraryPlaylist>,
    #[serde(default, deserialize_with = "null_default")]
    pub tags: Vec<LibraryTag>,
    #[serde(default, deserialize_with = "null_default")]
    pub favorite_track_ids: Vec<String>,
    #[serde(default, deserialize_with = "null_default")]
    pub track_markers: BTreeMap<String, Vec<TrackMarker>>,
    #[serde(default, deserialize_with = "null_default")]
    pub smart_playlists: Vec<SmartPlaylist>,
    #[serde(default, deserialize_with = "null_default")]
    pub track_keys: BTreeMap<String, String>,
    #[serde(default, deserialize_with = "crate::records::lenient_selected_source")]
    pub selected_source: Option<SelectedSource>,
    #[serde(default, deserialize_with = "null_default")]
    pub settings: AppSettings,
    /// Other top-level keys (`tracks` from the shell loader lands here and is never saved).
    #[serde(flatten, skip_serializing)]
    pub extra: Extra,
}

fn null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

impl LibraryShell {
    pub fn parse(json: &str) -> serde_json::Result<Self> {
        serde_json::from_str(json)
    }

    /// The JSON stored for one key.
    pub fn key_json(&self, key: ShellKey) -> serde_json::Result<String> {
        match key {
            ShellKey::Folders => serde_json::to_string(&self.folders),
            ShellKey::Playlists => serde_json::to_string(&self.playlists),
            ShellKey::Tags => serde_json::to_string(&self.tags),
            ShellKey::FavoriteTrackIds => serde_json::to_string(&self.favorite_track_ids),
            ShellKey::TrackMarkers => serde_json::to_string(&self.track_markers),
            ShellKey::SmartPlaylists => serde_json::to_string(&self.smart_playlists),
            ShellKey::TrackKeys => serde_json::to_string(&self.track_keys),
            ShellKey::SelectedSource => serde_json::to_string(&self.selected_source),
            ShellKey::Settings => serde_json::to_string(&self.settings),
        }
    }

    pub fn is_favorite(&self, track_id: &str) -> bool {
        self.favorite_track_ids.iter().any(|id| id == track_id)
    }

    pub fn playlist(&self, id: &str) -> Option<&LibraryPlaylist> {
        self.playlists.iter().find(|playlist| playlist.id == id)
    }

    pub fn tag(&self, id: &str) -> Option<&LibraryTag> {
        self.tags.iter().find(|tag| tag.id == id)
    }

    pub fn smart_playlist(&self, id: &str) -> Option<&SmartPlaylist> {
        self.smart_playlists
            .iter()
            .find(|playlist| playlist.id == id)
    }

    pub fn folder(&self, id: &str) -> Option<&LibraryFolder> {
        self.folders.iter().find(|folder| folder.id == id)
    }

    pub fn markers(&self, track_id: &str) -> &[TrackMarker] {
        self.track_markers
            .get(track_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nulls_as_defaults() {
        let shell = LibraryShell::parse(
            r#"{"tracks":{},"smartPlaylists":null,"trackKeys":null,"folders":[],"selectedSource":{"type":"folder","id":"x"}}"#,
        )
        .unwrap();
        assert!(shell.smart_playlists.is_empty());
        assert_eq!(shell.settings.appearance.app_transparency, 95.0);
        assert_eq!(shell.selected_source.unwrap().id.as_deref(), Some("x"));
    }
}
