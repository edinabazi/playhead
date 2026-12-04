//! The sidebar's top row: the logo, and the queue, search and settings buttons beside it. On
//! macOS the traffic lights sit above it.

use std::rc::Rc;

use gpui_kit::{div, prelude::*, px, svg, App, IntoElement, RenderOnce, Window};

use super::SidebarEvent;
use crate::theme;
use crate::widgets::{Icon, IconButton};

type Handler = Rc<dyn Fn(SidebarEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct SidebarHeader {
    queue_open: bool,
    on_event: Handler,
}

impl SidebarHeader {
    pub fn new(
        queue_open: bool,
        on_event: impl Fn(SidebarEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            queue_open,
            on_event: Rc::new(on_event),
        }
    }

    fn emit(
        &self,
        event: SidebarEvent,
    ) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
        let on_event = self.on_event.clone();
        move |_, window, cx| on_event(event.clone(), window, cx)
    }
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
            if self.queue_open {
                "Hide queue"
            } else {
                "Show queue"
            }
        );
        div()
            .flex()
            .flex_none()
            .h(px(theme::ICON_BUTTON))
            .items_center()
            .justify_between()
            .pl(px(theme::SPACE_4))
            .child(
                svg()
                    .path("images/playhead-logo.svg")
                    .w(px(theme::LOGO_WIDTH))
                    .h(px(theme::LOGO_HEIGHT))
                    .text_color(theme::ink()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::SPACE_1))
                    .child(
                        IconButton::new("sidebar-queue", Icon::ListPlus)
                            .active(self.queue_open)
                            .tooltip(queue_tooltip)
                            .on_click(self.emit(SidebarEvent::ToggleQueue)),
                    )
                    .child(
                        IconButton::new("sidebar-search", Icon::Search)
                            .tooltip(format!("Search library ({modifier} K)"))
                            .tooltip_hides_on_click()
                            .on_click(self.emit(SidebarEvent::OpenSearch)),
                    )
                    .child(
                        IconButton::new("sidebar-settings", Icon::Settings)
                            .tooltip(format!("Open settings ({modifier} ,)"))
                            .tooltip_hides_on_click()
                            .on_click(self.emit(SidebarEvent::OpenSettings)),
                    ),
            )
    }
}
