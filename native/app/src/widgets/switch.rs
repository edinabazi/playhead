//! The design system's switch: 32 × 18. Off, a `line_strong` track and a `ground` knob; on, an
//! `ink` track and an `on_ink` knob. The knob travels on `settle`.

use gpui_kit::{
    div, prelude::*, px, App, BoxShadow, ElementId, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};

use super::glide::glide;
use super::motion;
use crate::theme;

type Handler = Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

const WIDTH: f32 = 32.0;
const HEIGHT: f32 = 18.0;
const KNOB: f32 = 14.0;
const INSET: f32 = (HEIGHT - KNOB) / 2.0;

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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let checked = self.checked;
        let on_change = self.on_change;
        let knob_id = SharedString::from(format!("{:?}-knob", self.id));
        let at = glide(
            knob_id,
            if checked { 1.0 } else { 0.0 },
            theme::curves::settle(),
            window,
            cx,
        );
        let track = motion::mix(theme::line_strong(), theme::ink(), at);
        let knob = motion::mix(theme::ground(), theme::on_ink(), at);
        div()
            .id(self.id)
            .relative()
            .flex_none()
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .rounded(px(theme::RADIUS_FULL))
            .bg(track)
            .child(
                div()
                    .absolute()
                    .top(px(INSET))
                    .left(px(INSET + (WIDTH - HEIGHT) * at))
                    .size(px(KNOB))
                    .rounded(px(theme::RADIUS_FULL))
                    .bg(knob)
                    .shadow(vec![BoxShadow::new(
                        px(0.0),
                        px(theme::SHADOW_RAISED_Y),
                        theme::shadow_raised(),
                    )
                    .blur_radius(px(theme::SHADOW_RAISED_BLUR))]),
            )
            .on_click(move |_, window, cx| {
                if let Some(handler) = &on_change {
                    handler(&!checked, window, cx);
                }
            })
    }
}
