//! The design system's text field: a `frame` well in a hairline ring that turns `line_strong`
//! while it has focus or the pointer, holding a Kit `Input` with its own look turned off.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::{
    div, prelude::*, px, App, Entity, Focusable, IntoElement, ParentElement, RenderOnce, Styled,
    Window,
};

use crate::theme::{self, TextStyle, TypeStyled};

#[derive(IntoElement)]
pub struct Field {
    input: Entity<InputState>,
    height: f32,
}

impl Field {
    /// A field on its own line, `FIELD` tall.
    pub fn new(input: &Entity<InputState>) -> Self {
        Self {
            input: input.clone(),
            height: theme::FIELD,
        }
    }

    /// `CONTROL` tall, to sit in a row of selects and buttons.
    pub fn compact(mut self) -> Self {
        self.height = theme::CONTROL;
        self
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let style = if self.height < theme::FIELD {
            TextStyle::Footnote
        } else {
            TextStyle::Body
        };
        div()
            .h(px(self.height))
            .flex()
            .items_center()
            .rounded(px(theme::RADIUS_SM))
            .border_1()
            .border_color(if focused {
                theme::line_strong()
            } else {
                theme::hairline()
            })
            .hover(|field| field.border_color(theme::line_strong()))
            .bg(theme::frame())
            .child(
                Input::new(&self.input)
                    .appearance(false)
                    .w_full()
                    .h_full()
                    .px(px(theme::SPACE_5))
                    .text_style(style)
                    .text_color(theme::ink()),
            )
    }
}
