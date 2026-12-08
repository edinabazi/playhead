//! Stored library records, shaped exactly like Electron's `LibraryState` JSON.
//!
//! Every record keeps fields it does not know in `extra`, so a round trip through this app never
//! drops data the Electron app (or a newer version) wrote.

mod collections;
pub(crate) mod js_number;
mod smart_playlist;
mod track;

pub use collections::{
    lenient_selected_source, LibraryFolder, LibraryPlaylist, LibraryTag, MarkerColor,
    SelectedSource, SourceType, TrackMarker,
};
pub use smart_playlist::{
    FieldKind, MatchMode, SmartPlaylist, SmartPlaylistEntry, SmartPlaylistField,
    SmartPlaylistOperator, SmartPlaylistRule, SmartPlaylistRuleGroup,
};
pub use track::{LibraryArtwork, LibraryTrack, SoundCloudInfo};

/// Unknown JSON keys carried through unchanged.
pub type Extra = serde_json::Map<String, serde_json::Value>;
