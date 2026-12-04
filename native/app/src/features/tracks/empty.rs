//! What the list shows when the selected source has no tracks: a line of muted text in the
//! space the rows would take. No box.

use gpui_kit::{div, px, IntoElement, ParentElement, Styled};

use crate::theme::{self, TextStyle, TypeStyled};

const MIN_HEIGHT: f32 = 180.0;

pub fn empty_state() -> impl IntoElement {
    div()
        .flex()
        .flex_1()
        .min_h(px(MIN_HEIGHT))
        .mr(px(theme::SPACE_3))
        .items_center()
        .justify_center()
        .text_style(TextStyle::Body)
        .text_color(theme::muted())
        .child("No tracks here yet. Start by adding something.")
}
