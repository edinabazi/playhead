//! What a queue row carries while it is dragged, and the small pill that follows the pointer.

use gpui_kit::{Context, IntoElement, ParentElement, Render, SharedString, Styled, Window};

use crate::widgets::drag_pill::pill;

#[derive(Clone)]
pub struct QueueDrag {
    pub item_id: String,
    pub title: SharedString,
}

impl Render for QueueDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        pill().truncate().child(self.title.clone())
    }
}
