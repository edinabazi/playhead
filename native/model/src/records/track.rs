use serde::{Deserialize, Serialize};

use super::Extra;

/// A track as stored in the `tracks` table.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryTrack {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub path: String,
    #[serde(default)]
    pub file_name: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "super::js_number::opt"
    )]
    pub file_size: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "super::js_number::opt"
    )]
    pub file_modified_at: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_created_at: Option<i64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "super::js_number::opt"
    )]
    pub file_changed_at: Option<f64>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album_artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata_version: Option<u32>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "super::js_number::opt"
    )]
    pub track_number: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "super::js_number::opt"
    )]
    pub disk_number: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "super::js_number::opt"
    )]
    pub year: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artwork: Option<LibraryArtwork>,
    #[serde(default, serialize_with = "super::js_number::num")]
    pub duration: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_format: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "super::js_number::opt"
    )]
    pub sample_rate: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bit_depth: Option<u8>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "super::js_number::opt"
    )]
    pub bit_rate: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "super::js_number::opt"
    )]
    pub bpm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bpm_source: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "super::js_number::opt"
    )]
    pub replay_gain_db: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "super::js_number::opt"
    )]
    pub replay_gain_album_db: Option<f64>,
    /// ReplayGain peaks as linear sample values (1.0 = full scale).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "super::js_number::opt"
    )]
    pub replay_gain_peak: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "super::js_number::opt"
    )]
    pub replay_gain_album_peak: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "super::js_number::opt"
    )]
    pub cue_start: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "super::js_number::opt"
    )]
    pub cue_end: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub musical_key: Option<String>,
    #[serde(default)]
    pub folder_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soundcloud: Option<SoundCloudInfo>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryArtwork {
    #[serde(default)]
    pub mime_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub src: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_url: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// The SoundCloud part of a streamed track. Only what the UI reads is typed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundCloudInfo {
    #[serde(default, serialize_with = "super::js_number::num")]
    pub id: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permalink_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artwork_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default)]
    pub streamable: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

const UNKNOWN_ARTIST: &str = "Unknown Artist";

impl LibraryTrack {
    /// The artist the library groups by: album artist, then artist, then "Unknown Artist".
    pub fn display_artist(&self) -> &str {
        let album_artist = self.album_artist.as_deref().map(str::trim).unwrap_or("");
        if !album_artist.is_empty() {
            return album_artist;
        }
        let artist = self.artist.trim();
        if artist.is_empty() {
            UNKNOWN_ARTIST
        } else {
            artist
        }
    }

    /// Title shown in lists, falling back to the file name.
    pub fn display_title(&self) -> &str {
        if self.title.trim().is_empty() {
            &self.file_name
        } else {
            &self.title
        }
    }

    pub fn is_soundcloud(&self) -> bool {
        self.soundcloud.is_some() || self.source.as_deref() == Some("soundcloud")
    }

    /// True for HTTP/HTTPS network streams (Subsonic, Jellyfin, WebDAV, direct URLs).
    pub fn is_network_stream(&self) -> bool {
        playhead_core::stream::is_http_url(&self.path)
    }

    /// True for tracks backed by a remote URL rather than a local filesystem path.
    pub fn is_remote(&self) -> bool {
        self.is_soundcloud() || self.is_network_stream()
    }

    /// The local artwork file, decoded from its `playhead-artwork://` URL.
    pub fn artwork_file(&self) -> Option<String> {
        crate::ids::artwork_file(self.artwork.as_ref()?.src.as_deref()?)
    }

    /// Local artwork file path or remote URL, whichever the track has.
    pub fn artwork_src(&self) -> Option<&str> {
        if let Some(src) = self.artwork.as_ref().and_then(|art| art.src.as_deref()) {
            return Some(src);
        }
        self.soundcloud
            .as_ref()
            .and_then(|sc| sc.artwork_url.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_unknown_fields() {
        let json = r#"{"id":"a","path":"/m/a.flac","fileName":"a.flac","title":"A","artist":"B","duration":12.5,"folderId":"f","futureField":{"x":1}}"#;
        let track: LibraryTrack = serde_json::from_str(json).unwrap();
        assert_eq!(track.extra.get("futureField").unwrap()["x"], 1);
        let back: serde_json::Value = serde_json::to_value(&track).unwrap();
        let original: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(back, original);
    }

    #[test]
    fn display_artist_prefers_album_artist() {
        let mut track = LibraryTrack {
            artist: "Solo".into(),
            ..Default::default()
        };
        assert_eq!(track.display_artist(), "Solo");
        track.album_artist = Some("Band".into());
        assert_eq!(track.display_artist(), "Band");
        track.album_artist = None;
        track.artist = " ".into();
        assert_eq!(track.display_artist(), "Unknown Artist");
    }
}
