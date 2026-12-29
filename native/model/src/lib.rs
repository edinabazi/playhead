//! Playhead's app logic, kept free of any UI toolkit so it can be tested without a window.
//!
//! Records here serialise to exactly the JSON the Electron app stores in `library.sqlite`, so both
//! apps can open the same data folder.

pub mod actions;
pub mod analysis;
pub mod audio;
pub mod backup;
pub mod bars;
pub mod bundled;
pub mod changelog;
pub mod error;
pub mod failure;
pub mod format;
pub mod harmonic;
pub mod health;
pub mod history;
pub mod ids;
pub mod levels;
pub mod library_runtime;
pub mod list;
pub mod lyrics;
pub mod marker_range;
pub mod menu_position;
pub mod metadata;
pub mod motion;
pub mod navigation;
pub mod network;
pub mod onboarding;
pub mod paths;
pub mod phrase;
pub mod playback_loop;
pub mod player;
pub mod playlist_format;
pub mod playlist_io;
pub mod positions;
pub mod proximity;
pub mod queue;
pub mod records;
pub mod runtime;
pub mod scan;
pub mod search;
pub mod settings;
pub mod shell;
pub mod sidebar;
pub mod sleep;
pub mod soundcloud;
pub mod source;
pub mod store;
pub mod track_list;
pub mod waveform;
pub mod window_state;

pub use error::{ModelError, Result};
pub use playhead_core::library::TrackQuery;
