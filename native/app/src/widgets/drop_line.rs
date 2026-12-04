//! The 2 px primary line that shows where a dragged row will land (`DropIndicator`).

use gpui_kit::{div, prelude::*, px, IntoElement, Styled};
use playhead_model::list::DropEdge;

use crate::theme;

/// Drawn over the top or bottom edge of a `relative()` row, `inset` px in from each side.
pub fn drop_line(edge: DropEdge, inset: f32) -> impl IntoElement {
    div()
        .absolute()
        .left(px(inset))
        .right(px(inset))
        .h(px(2.0))
        .rounded_full()
        .bg(theme::primary())
        .map(|line| match edge {
            DropEdge::Before => line.top(px(-1.0)),
            DropEdge::After => line.bottom(px(-1.0)),
        })
}
