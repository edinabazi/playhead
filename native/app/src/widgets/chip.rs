//! Chips and keycaps from the design system. A chip is one of a set that turns on and off (file
//! formats); a keycap shows one key of a shortcut.

use gpui_kit::{
    div, prelude::*, px, App, ClickEvent, ElementId, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};

use crate::theme::{self, TextStyle, TypeStyled};

type Handler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// 28 px, fully round. On: a `wash` fill and `ink` word. Off: a `hairline` ring, `muted` word.
#[derive(IntoElement)]
pub struct Chip {
    id: ElementId,
    label: SharedString,
    on: bool,
    on_click: Option<Handler>,
}

impl Chip {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            on,
            on_click: None,
        }
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Chip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let on = self.on;
        div()
            .id(self.id)
            .h(px(28.0))
            .px(px(theme::SPACE_5))
            .flex()
            .items_center()
            .rounded(px(theme::RADIUS_FULL))
            .border_1()
            .text_style(TextStyle::Footnote)
            .when(on, |chip| {
                chip.bg(theme::wash())
                    .border_color(theme::wash())
                    .text_color(theme::ink())
            })
            .when(!on, |chip| {
                chip.border_color(theme::hairline())
                    .text_color(theme::muted())
                    .hover(|s| s.bg(theme::hover()).text_color(theme::ink()))
            })
            .when_some(self.on_click, |chip, handler| chip.on_click(handler))
            .child(self.label)
    }
}

/// One key: at least 26 px square, a `hairline` ring with a heavier bottom edge, a caption.
pub fn keycap(key: impl Into<SharedString>) -> impl IntoElement {
    div()
        .min_w(px(26.0))
        .h(px(26.0))
        .px(px(theme::SPACE_3 - theme::SPACE_1))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(theme::RADIUS_XS))
        .border_1()
        .border_b_2()
        .border_color(theme::hairline())
        .text_style(TextStyle::Caption)
        .text_color(theme::ink())
        .child(key.into())
}
