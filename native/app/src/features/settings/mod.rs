//! The Settings dialog: eight panes and a search across them, every change saved as it is made.

mod analysis;
mod dialog;
mod nav;
mod panes;
mod rows;
mod search;
mod transparency;

pub use dialog::{SettingsDialog, SettingsHooks};
