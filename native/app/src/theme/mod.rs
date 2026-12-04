//! Design tokens from the Playhead design system. Views use these, never literals.

// The token set is the design system's full set; views pick from it as they move over, and
// the last step of the design system pass drops these allowances.
#[allow(dead_code)]
pub mod colors;
mod component;
#[allow(dead_code)]
pub mod curves;
#[allow(dead_code)]
pub mod fonts;
mod look;
#[allow(dead_code)]
pub mod metrics;
#[allow(dead_code)]
pub mod palette;
#[allow(dead_code)]
pub mod typography;

pub use colors::*;
pub use component::install as install_component_theme;
pub use fonts::*;
pub use look::follow as follow_theme;
pub use metrics::*;
#[allow(unused_imports)]
pub use palette::{
    alpha, appearance, card, danger, faint, frame, glass, ground, hairline, hover, hover_tint, ink,
    line_strong, marker_color, muted, on_ink, scrim, segment_thumb, segment_track, set_appearance,
    shadow_overlay, shadow_raised, wash, wash_tint,
};
#[allow(unused_imports)]
pub use typography::{TextStyle, TypeStyled};
