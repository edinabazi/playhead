//! The box that covers the waveform when a track cannot play (`PlaybackError.tsx`).

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::Sizable;
use gpui_kit::{
    div, px, App, ClickEvent, FontWeight, IntoElement, ParentElement, RenderOnce, Styled, Window,
};

use playhead_model::failure::PlaybackFailure;

use crate::theme;
use crate::widgets::icon::{icon, Icon};

type Handler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct PlaybackError {
    pub failure: PlaybackFailure,
    pub on_retry: Handler,
}

impl RenderOnce for PlaybackError {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let on_retry = self.on_retry;
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .gap(px(12.0))
            .px(px(12.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(theme::white(0.08))
            .bg(theme::white(0.035))
            .child(
                div()
                    .flex_none()
                    .child(icon(Icon::Info, 17.0, theme::text_secondary())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .line_height(px(14.0))
                            .child(self.failure.title),
                    )
                    .child(
                        div()
                            .mt(px(4.0))
                            .text_size(px(11.0))
                            .line_height(px(14.0))
                            .text_color(theme::text_secondary())
                            .child(self.failure.message),
                    ),
            )
            .child(
                Button::new("retry-playback")
                    .with_variant(gpui_kit::component::button::ButtonVariant::Secondary)
                    .small()
                    .flex_none()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(icon(Icon::RotateCcw, 14.0, theme::foreground()))
                            .child("Retry"),
                    )
                    .on_click(move |event, window, cx| on_retry(event, window, cx)),
            )
    }
}
