//! The 2 px ink line that shows where a dragged row will land (`DropIndicator`).

use gpui_kit::{div, prelude::*, px, IntoElement, Styled};
use playhead_model::list::DropEdge;

use crate::theme;

const THICKNESS: f32 = 2.0;

/// Drawn over the top or bottom edge of a `relative()` row, `inset` px in from each side.
pub fn drop_line(edge: DropEdge, inset: f32) -> impl IntoElement {
    div()
        .absolute()
        .left(px(inset))
        .right(px(inset))
        .h(px(THICKNESS))
        .rounded_full()
        .bg(theme::ink())
        .map(|line| match edge {
            DropEdge::Before => line.top(px(-THICKNESS / 2.0)),
            DropEdge::After => line.bottom(px(-THICKNESS / 2.0)),
        })
}
