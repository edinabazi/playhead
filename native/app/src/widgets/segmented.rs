//! A choice of two to five short options shown at once (the design system's Segmented): equal
//! segments on a `segment_track`, and one `segment_thumb` pill that glides to the chosen one.

use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, App, BoxShadow, ElementId, FontWeight, IntoElement, ParentElement,
    RenderOnce, SharedString, Styled, Window,
};

use super::glide::glide;
use crate::theme::{self, TextStyle, TypeStyled};

type Handler = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;

const HEIGHT: f32 = 28.0;
pub const INSET: f32 = 2.0;

#[derive(IntoElement)]
pub struct Segmented {
    id: SharedString,
    options: Vec<SharedString>,
    selected: usize,
    width: f32,
    on_change: Option<Handler>,
}

impl Segmented {
    /// `width` is each segment's: they are equal, so the pill can travel between them.
    pub fn new(id: impl Into<SharedString>, width: f32) -> Self {
        Self {
            id: id.into(),
            options: Vec::new(),
            selected: 0,
            width,
            on_change: None,
        }
    }

    pub fn options<S: Into<SharedString>>(mut self, options: impl IntoIterator<Item = S>) -> Self {
        self.options = options.into_iter().map(Into::into).collect();
        self
    }

    pub fn selected(mut self, index: usize) -> Self {
        self.selected = index;
        self
    }

    /// Called with the option's index when one other than the chosen one is clicked.
    pub fn on_change(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let width = self.width;
        let selected = self.selected;
        let left = glide(
            ElementId::Name(format!("{}-thumb", self.id).into()),
            f64::from(INSET + selected as f32 * width),
            theme::curves::glide(),
            window,
            cx,
        );
        let segments = self.options.into_iter().enumerate().map(|(index, label)| {
            let chosen = index == selected;
            let on_change = self.on_change.clone();
            div()
                .id(ElementId::Name(format!("{}-{index}", self.id).into()))
                .relative()
                .w(px(width))
                .h(px(HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .text_style(TextStyle::Footnote)
                .font_weight(FontWeight::MEDIUM)
                .line_height(px(theme::LINE_CONTROL))
                .text_color(if chosen { theme::ink() } else { theme::muted() })
                .when(!chosen, |segment| {
                    segment.hover(|s| s.text_color(theme::ink())).when_some(
                        on_change,
                        |segment, handler| {
                            segment.on_click(move |_, window, cx| handler(index, window, cx))
                        },
                    )
                })
                .child(label)
        });
        div()
            .relative()
            .flex()
            .flex_none()
            .p(px(INSET))
            .rounded(px(theme::RADIUS_SM))
            .bg(theme::segment_track())
            .child(
                div()
                    .absolute()
                    .top(px(INSET))
                    .left(px(left))
                    .w(px(width))
                    .h(px(HEIGHT))
                    .rounded(px(theme::RADIUS_SM - INSET))
                    .bg(theme::segment_thumb())
                    .shadow(vec![BoxShadow::new(
                        px(0.0),
                        px(theme::SHADOW_RAISED_Y),
                        theme::shadow_raised(),
                    )
                    .blur_radius(px(theme::SHADOW_RAISED_BLUR))]),
            )
            .children(segments)
    }
}
