//! What a queue row carries while it is dragged, and the small card that follows the pointer.

use gpui_kit::{
    div, px, Context, FontWeight, IntoElement, ParentElement, Render, SharedString, Styled, Window,
};

use crate::theme;

#[derive(Clone)]
pub struct QueueDrag {
    pub item_id: String,
    pub title: SharedString,
}

impl Render for QueueDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(12.0))
            .bg(theme::popover_background())
            .border_1()
            .border_color(theme::white(0.1))
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .max_w(px(220.0))
            .truncate()
            .child(self.title.clone())
    }
}
