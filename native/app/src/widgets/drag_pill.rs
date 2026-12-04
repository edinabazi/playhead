//! The small pill that follows the pointer while something is dragged.

use gpui_kit::{
    div, prelude::*, px, Context, FontWeight, IntoElement, Pixels, Point, Render, SharedString,
    Styled, Window,
};

use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};

const MAX_WIDTH: f32 = 260.0;
const ICON: f32 = 13.0;

/// The pill's surface, a small tooltip-like glass, for anything dragged.
pub fn pill() -> gpui_kit::Div {
    div()
        .max_w(px(MAX_WIDTH))
        .px(px(theme::SPACE_4))
        .py(px(theme::SPACE_2))
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::glass())
        .shadow(vec![gpui_kit::BoxShadow::new(
            px(0.0),
            px(theme::SHADOW_FLOATING_Y),
            theme::shadow_overlay(),
        )
        .blur_radius(px(theme::SHADOW_FLOATING_BLUR))])
        .text_style(TextStyle::Caption)
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::ink())
}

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
        let pill = pill()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_3))
            .child(icon(self.icon, ICON, theme::muted()))
            .child(div().min_w_0().truncate().child(self.label.clone()));
        div()
            .pl(self.grab.x + px(theme::SPACE_4))
            .pt(self.grab.y + px(theme::SPACE_4))
            .child(pill)
    }
}
