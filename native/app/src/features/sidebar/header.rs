//! `SidebarShell`'s top row: the logo and the queue, search and settings buttons.

use gpui_kit::{div, prelude::*, px, svg, App, IntoElement, RenderOnce, Window};

use crate::theme;
use crate::widgets::{Icon, IconButton};

#[derive(IntoElement, Default)]
pub struct SidebarHeader {
    pub queue_open: bool,
}

fn modifier_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl"
    }
}

impl RenderOnce for SidebarHeader {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let modifier = modifier_label();
        let queue_tooltip = format!(
            "{} ({modifier} L)",
            if self.queue_open { "Hide queue" } else { "Show queue" }
        );
        div()
            .flex()
            .flex_none()
            .min_h(px(30.0))
            .items_center()
            .justify_between()
            .child(
                svg()
                    .path("images/playhead-logo.svg")
                    .w(px(theme::LOGO_WIDTH))
                    .h(px(theme::LOGO_HEIGHT))
                    .text_color(theme::foreground()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .mr(px(-8.0))
                    .mt(px(2.0))
                    .child(
                        IconButton::new("sidebar-queue", Icon::ListPlus)
                            .active(self.queue_open)
                            .tooltip(queue_tooltip),
                    )
                    .child(
                        IconButton::new("sidebar-search", Icon::Search)
                            .tooltip(format!("Search library ({modifier} K)")),
                    )
                    .child(
                        IconButton::new("sidebar-settings", Icon::Settings)
                            .tooltip(format!("Open settings ({modifier} ,)")),
                    ),
            )
    }
}
