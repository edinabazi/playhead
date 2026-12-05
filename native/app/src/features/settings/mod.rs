//! The Settings dialog: eight panes and a search across them, every change saved as it is made.

mod dialog;
mod nav;
mod panes;
pub(crate) mod rows;
mod search;
mod transparency;

pub use dialog::{SettingsDialog, SettingsHooks, SettingsStores};
pub use panes::CareTool;
