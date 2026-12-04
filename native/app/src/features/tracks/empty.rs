//! The dashed box shown when the selected source has no tracks.

use gpui_kit::{div, px, FontWeight, IntoElement, ParentElement, Styled};

use crate::theme;

pub fn empty_state() -> impl IntoElement {
    div()
        .flex()
        .flex_1()
        .min_h(px(180.0))
        .mt(px(4.0))
        .mb(px(16.0))
        .mr(px(8.0))
        .items_center()
        .justify_center()
        .rounded(px(28.0))
        .border_1()
        .border_color(theme::white(0.10))
        .bg(theme::white(0.025))
        .text_size(px(theme::TEXT_BASE))
        .font_weight(FontWeight::NORMAL)
        .text_color(theme::text_secondary())
        .child("No tracks here yet. Start by adding something.")
}
