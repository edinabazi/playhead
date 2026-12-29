//! Design tokens from the Playhead design system. Views use these, never literals.

pub mod colors;
mod component;
pub mod cover;
pub mod curves;
pub mod desktop;
pub mod fonts;
mod look;
pub mod metrics;
pub mod palette;
pub mod typography;

pub use colors::*;
pub use component::install as install_component_theme;
pub use fonts::*;
pub use look::follow as follow_theme;
pub use metrics::*;
pub use palette::{
    alpha, brand, card, danger, faint, frame, glass, ground, hairline, hover_tint, ink,
    line_strong, marker_color, muted, on_brand, on_ink, palette_for, scrim, segment_thumb,
    segment_track, shadow_floating, shadow_overlay, shadow_raised, soundcloud, wash, wash_tint,
};
pub use typography::{TextStyle, TypeStyled};
