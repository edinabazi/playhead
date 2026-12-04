//! Playhead's app logic, kept free of any UI toolkit so it can be tested without a window.
//!
//! Records here serialise to exactly the JSON the Electron app stores in `library.sqlite`, so both
//! apps can open the same data folder.

pub mod paths;
pub mod window_state;
