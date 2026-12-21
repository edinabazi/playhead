//! The player section: now playing, waveform, transport, level meters, and the Sound card
//! the root view docks at the window's right edge.

mod cast_button;
mod comment_composer;
mod comments;
mod eq;
mod error;
mod levels;
mod levels_motion;
pub(crate) mod loop_region;
mod marker_bubble;
pub(crate) mod markers;
mod now_playing;
pub(crate) mod play_button;
mod signal_path;
mod sleep_button;
mod sound;
mod swap;
mod info_line;
mod track_info;
mod transport;
mod view;
mod volume;
pub(crate) mod waveform;
mod waveform_motion;
mod waveform_view;

pub use sound::{dock as sound_dock, DockEvent, SoundDock};
pub use view::Player;
pub(crate) use play_button::play_button;
