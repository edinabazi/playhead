//! The main window frame: native corners, controls and blur, plus saving its size and position.

mod frame;
mod state;

pub use frame::{drag_region, window_options};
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
