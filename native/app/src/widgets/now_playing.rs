//! `NowPlayingBars`: four primary-coloured bars beside the playing track.

use gpui_kit::{div, prelude::*, px, App, IntoElement, RenderOnce, Styled, Window};

use crate::theme;

const HEIGHTS: [f32; 4] = [5.0, 10.0, 7.0, 13.0];

#[derive(IntoElement)]
pub struct NowPlayingBars {
    heights: [f32; 4],
    size: f32,
}

impl Default for NowPlayingBars {
    fn default() -> Self {
        Self {
            heights: HEIGHTS,
            size: 16.0,
        }
    }
}

impl NowPlayingBars {
    /// The taller bars over the queue's now-playing cover (`QueuePanel.tsx`).
    pub fn large() -> Self {
        Self {
            heights: [6.0, 12.0, 8.0, 15.0],
            size: 20.0,
        }
    }
}

impl RenderOnce for NowPlayingBars {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .flex()
            .size(px(self.size))
            .items_center()
            .justify_center()
            .gap(px(1.5))
            .children(self.heights.map(|height| {
                div()
                    .w(px(2.0))
                    .h(px(height))
                    .rounded(px(1.0))
                    .bg(theme::primary())
            }))
    }
}
