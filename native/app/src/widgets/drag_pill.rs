//! The small pill that follows the pointer while something is dragged.

use gpui_kit::{
    div, prelude::*, px, Context, FontWeight, IntoElement, Pixels, Point, Render, SharedString,
    Styled, Window,
};

use crate::theme;
use crate::widgets::icon::{icon, Icon};

pub struct DragPill {
    icon: Icon,
    label: SharedString,
    /// Where the item was grabbed; GPUI draws the view that far up and left of the pointer.
    grab: Point<Pixels>,
}

impl DragPill {
    pub fn new(icon: Icon, label: SharedString, grab: Point<Pixels>) -> Self {
        Self { icon, label, grab }
    }
}

impl Render for DragPill {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let pill = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .max_w(px(260.0))
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(8.0))
            .bg(theme::popover_background())
            .border_1()
            .border_color(theme::border())
            .shadow_md()
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::foreground())
            .child(icon(self.icon, 13.0, theme::text_secondary()))
            .child(div().min_w_0().truncate().child(self.label.clone()));
        div()
            .pl(self.grab.x + px(10.0))
            .pt(self.grab.y + px(10.0))
            .child(pill)
    }
}
