//! `NowPlayingBars`: four primary-coloured bars beside the playing track.

use gpui_kit::{div, prelude::*, px, App, IntoElement, RenderOnce, Styled, Window};

use crate::theme;

const HEIGHTS: [f32; 4] = [5.0, 10.0, 7.0, 13.0];

#[derive(IntoElement, Default)]
pub struct NowPlayingBars;

impl RenderOnce for NowPlayingBars {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .flex()
            .size(px(16.0))
            .items_center()
            .justify_center()
            .gap(px(1.5))
            .children(HEIGHTS.map(|height| {
                div()
                    .w(px(2.0))
                    .h(px(height))
                    .rounded(px(1.0))
                    .bg(theme::primary())
            }))
    }
}
