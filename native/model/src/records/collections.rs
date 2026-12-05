use serde::{Deserialize, Serialize};

use super::Extra;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryFolder {
    pub id: String,
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub track_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata_version: Option<u32>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryPlaylist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub track_ids: Vec<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(flatten)]
    pub extra: Extra,
}

/// Tags have the same shape as playlists; only the meaning differs.
pub type LibraryTag = LibraryPlaylist;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceType {
    Folder,
    Playlist,
    Tag,
    Loved,
    RecentlyPlayed,
    Soundcloud,
    LibraryArtists,
    LibraryArtist,
    LibraryAlbums,
    LibraryAlbum,
    LibraryTracks,
    SmartPlaylist,
}

impl SourceType {
    /// The `sourceType` string the core track query takes.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::Playlist => "playlist",
            Self::Tag => "tag",
            Self::Loved => "loved",
            Self::RecentlyPlayed => "recently-played",
            Self::Soundcloud => "soundcloud",
            Self::LibraryArtists => "library-artists",
            Self::LibraryArtist => "library-artist",
            Self::LibraryAlbums => "library-albums",
            Self::LibraryAlbum => "library-album",
            Self::LibraryTracks => "library-tracks",
            Self::SmartPlaylist => "smart-playlist",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectedSource {
    #[serde(rename = "type")]
    pub kind: SourceType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl SelectedSource {
    pub fn new(kind: SourceType, id: Option<String>) -> Self {
        Self {
            kind,
            id,
            path: None,
            extra: Extra::new(),
        }
    }

    pub fn is(&self, kind: SourceType, id: &str) -> bool {
        self.kind == kind && self.id.as_deref() == Some(id)
    }
}

/// A saved selection this app can't read (a kind of page it doesn't have, such as an earlier
/// build's `library-health`) loads as no selection instead of failing what holds it.
pub fn lenient_selected_source<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<SelectedSource>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| serde_json::from_value(value).ok()))
}

#[cfg(test)]
mod lenient_tests {
    use super::*;

    #[derive(Deserialize)]
    struct Holder {
        #[serde(default, deserialize_with = "lenient_selected_source")]
        selected: Option<SelectedSource>,
    }

    #[test]
    fn an_unknown_kind_of_page_reads_as_no_selection() {
        let unknown: Holder =
            serde_json::from_str(r#"{"selected":{"type":"library-health"}}"#).unwrap();
        assert!(unknown.selected.is_none());
        let known: Holder =
            serde_json::from_str(r#"{"selected":{"type":"playlist","id":"p"}}"#).unwrap();
        assert!(known.selected.unwrap().is(SourceType::Playlist, "p"));
        let none: Holder = serde_json::from_str(r#"{"selected":null}"#).unwrap();
        assert!(none.selected.is_none());
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkerColor {
    #[default]
    Yellow,
    Orange,
    Red,
    Pink,
    Purple,
    Blue,
    Cyan,
    Green,
}

impl MarkerColor {
    pub const ALL: [Self; 8] = [
        Self::Yellow,
        Self::Orange,
        Self::Red,
        Self::Pink,
        Self::Purple,
        Self::Blue,
        Self::Cyan,
        Self::Green,
    ];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackMarker {
    pub id: String,
    #[serde(serialize_with = "super::js_number::num")]
    pub time: f64,
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<MarkerColor>,
    /// Optional DJ hot cue slot (`1..=8`) for instant `1`–`8` keyboard jump.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<u8>,
    #[serde(flatten)]
    pub extra: Extra,
}
