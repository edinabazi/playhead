//! The on/off switch from `components/ui/switch.tsx`: a 48 × 28 pill, primary when on, with a
//! white 20 px thumb.

use gpui_kit::{
    div, prelude::*, px, App, ElementId, IntoElement, ParentElement, RenderOnce, Styled, Window,
};

use crate::theme;

type Handler = Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    checked: bool,
    on_change: Option<Handler>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            checked: false,
            on_change: None,
        }
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    /// Called with the new value when clicked.
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let checked = self.checked;
        let on_change = self.on_change;
        div()
            .id(self.id)
            .relative()
            .flex_none()
            .w(px(48.0))
            .h(px(28.0))
            .rounded_full()
            .border_1()
            .cursor_pointer()
            .when(checked, |track| {
                track.border_color(theme::primary()).bg(theme::primary())
            })
            .when(!checked, |track| {
                track.border_color(theme::white(0.1)).bg(theme::white(0.1))
            })
            .child(
                div()
                    .absolute()
                    .top(px(3.0))
                    .left(px(if checked { 22.0 } else { 4.0 }))
                    .size(px(20.0))
                    .rounded_full()
                    .bg(gpui_kit::white())
                    .shadow_md(),
            )
            .on_click(move |_, window, cx| {
                if let Some(handler) = &on_change {
                    handler(&!checked, window, cx);
                }
            })
    }
}
