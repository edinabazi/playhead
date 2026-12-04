//! Design tokens taken from the Electron renderer's `index.css`. Views use these, never literals.

// The token set is the full palette from index.css; features pick from it as they land.
#[allow(dead_code)]
pub mod colors;
mod component;
#[allow(dead_code)]
pub mod fonts;
#[allow(dead_code)]
pub mod metrics;

pub use colors::*;
pub use component::install as install_component_theme;
pub use fonts::*;
pub use metrics::*;
