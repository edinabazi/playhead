//! The main window frame: native corners, controls and blur, plus saving its size and position.

mod decorations;
mod drag;
mod frame;
pub mod native;
pub mod native_layers;
mod state;

pub use decorations::{client_decorations, CAPTION_HEIGHT};
pub use drag::{caption_strip, drag_region, drag_root, no_drag};
pub use frame::{resize_animated, window_options};
pub use state::{frame_of, save_later};

/// A keystroke with the primary shortcut modifier: ⌘ on macOS, Ctrl elsewhere.
#[cfg(target_os = "macos")]
#[macro_export]
macro_rules! primary_key {
    ($key:literal) => {
        concat!("cmd-", $key)
    };
}
#[cfg(not(target_os = "macos"))]
#[macro_export]
macro_rules! primary_key {
    ($key:literal) => {
        concat!("ctrl-", $key)
    };
}
