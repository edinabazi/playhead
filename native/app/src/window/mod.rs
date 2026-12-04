//! The main window frame: native corners, controls and blur, plus saving its size and position.

mod frame;
mod state;

pub use frame::{drag_region, window_options};
pub use state::{frame_of, save_later};
