//! Library edits, ported from `use-library-actions.ts` and `App.tsx`.
//!
//! Each action changes a [`LibraryShell`] in place and returns which keys to save and what toast
//! to show, so the view layer only has to persist and display.

mod collections;
mod favorites;
mod folders;
mod markers;
mod smart_playlists;

pub use collections::{
    add_to_collection, create_collection, delete_collection, remove_from_collection,
    rename_collection, reorder_in_playlist, CollectionKind,
};
pub use favorites::{remove_tracks, toggle_favorite};
pub use folders::remove_folder;
pub use markers::{
    add_marker, clear_hot_cue, delete_marker, hot_cue_at, import_hot_cues, marker_slot_map,
    remove_all_cue_points, remove_cue_points, set_hot_cue, update_marker, IncomingCue,
    MAX_HOT_CUES,
};
pub use smart_playlists::{
    delete_smart_playlist, new_rule, save_smart_playlist, SmartPlaylistDraft,
};

use crate::shell::ShellKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Success,
    Info,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Toast {
    Message {
        text: String,
        tone: Tone,
    },
    /// "Added to Loved" with the track's artwork and title.
    Track {
        action: String,
        track_id: String,
        detail: Option<String>,
    },
}

impl Toast {
    pub fn message(text: impl Into<String>) -> Self {
        Self::Message {
            text: text.into(),
            tone: Tone::Success,
        }
    }
}

/// What an action changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Change {
    pub keys: Vec<ShellKey>,
    pub toast: Option<Toast>,
}

impl Change {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn keys(keys: &[ShellKey]) -> Self {
        Self {
            keys: keys.to_vec(),
            toast: None,
        }
    }

    pub fn with_toast(mut self, toast: Toast) -> Self {
        self.toast = Some(toast);
        self
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

pub(crate) fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
