//! One sidebar row (`SidebarItem.tsx`): icon, label, optional disclosure chevron and a count.

use gpui_kit::{
    div, prelude::*, px, App, ClickEvent, ElementId, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};

use crate::features::tracks::DraggedTracks;
use crate::theme;
use crate::widgets::icon::{icon, Icon};

type Handler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
pub type DropHandler = Box<dyn Fn(&DraggedTracks, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct SidebarItem {
    id: ElementId,
    icon: Icon,
    label: SharedString,
    detail: Option<SharedString>,
    active: bool,
    depth: usize,
    expanded: Option<bool>,
    on_click: Option<Handler>,
    on_toggle: Option<Handler>,
    on_drop: Option<DropHandler>,
}

impl SidebarItem {
    pub fn new(id: impl Into<ElementId>, icon: Icon, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon,
            label: label.into(),
            detail: None,
            active: false,
            depth: 0,
            expanded: None,
            on_click: None,
            on_toggle: None,
            on_drop: None,
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }

    /// Shows a chevron that calls `on_toggle`; `expanded` turns it down.
    pub fn disclosure(
        mut self,
        expanded: bool,
        on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.expanded = Some(expanded);
        self.on_toggle = Some(Box::new(on_toggle));
        self
    }

    /// Takes dragged track rows (`onDropTrack`), lighting up while they are over the row.
    pub fn on_drop_tracks(mut self, handler: DropHandler) -> Self {
        self.on_drop = Some(handler);
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for SidebarItem {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let color = if self.active {
            theme::foreground()
        } else {
            theme::text_secondary()
        };
        let group = SharedString::from(format!("sidebar-item-{:?}", self.id));
        let indent = if self.depth > 0 {
            8.0 + self.depth as f32 * theme::SIDEBAR_INDENT
        } else {
            8.0
        };
        let mut row = div()
            .id(self.id)
            .group(group.clone())
            .relative()
            .flex()
            .items_center()
            .gap(px(8.0))
            .mx(px(-8.0))
            .min_h(px(theme::SIDEBAR_ITEM_HEIGHT))
            .pl(px(indent))
            .pr(px(8.0))
            .py(px(4.0))
            .rounded(px(theme::SIDEBAR_ITEM_RADIUS))
            .text_size(px(theme::TEXT_BASE))
            .font_weight(gpui_kit::FontWeight::MEDIUM)
            .line_height(px(theme::TEXT_BASE * 1.35))
            .text_color(color)
            .when(self.active, |row| row.bg(theme::surface_hover()))
            .when(!self.active, |row| {
                row.hover(|style| {
                    style
                        .bg(theme::surface_hover())
                        .text_color(theme::foreground())
                })
            })
            .child(
                icon(self.icon, 17.0, color)
                    .group_hover(group.clone(), |s| s.text_color(theme::foreground())),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(4.0))
                    .child(div().min_w_0().truncate().child(self.label))
                    .when_some(
                        self.expanded.zip(self.on_toggle),
                        |row, (expanded, toggle)| {
                            row.child(
                                div()
                                    .id("disclosure")
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .h(px(18.0))
                                    .w(px(12.0))
                                    .text_color(theme::text_tertiary())
                                    .hover(|s| s.text_color(theme::foreground()))
                                    .child(icon(
                                        if expanded {
                                            Icon::ChevronDown
                                        } else {
                                            Icon::ChevronRight
                                        },
                                        12.0,
                                        theme::text_tertiary(),
                                    ))
                                    .on_click(move |event, window, cx| {
                                        cx.stop_propagation();
                                        toggle(event, window, cx);
                                    }),
                            )
                        },
                    ),
            )
            .when_some(self.detail, |row, detail| {
                row.child(
                    div()
                        .flex_none()
                        .font_family(theme::mono_family())
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .text_size(px(theme::TEXT_XS))
                        .text_color(theme::text_tertiary())
                        .child(detail),
                )
            });
        if let Some(handler) = self.on_click {
            row = row.on_click(handler);
        }
        if let Some(handler) = self.on_drop {
            row = row
                .drag_over::<DraggedTracks>(|style, _, _, _| {
                    style
                        .bg(theme::primary_alpha(0.18))
                        .text_color(theme::foreground())
                })
                .on_drop(move |dragged: &DraggedTracks, window, cx| {
                    cx.stop_propagation();
                    handler(dragged, window, cx);
                });
        }
        row
    }
}

/// `SidebarEmpty`: grey text where a group has nothing to list.
pub fn sidebar_empty(text: &'static str) -> impl IntoElement {
    div()
        .text_size(px(theme::TEXT_BASE))
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .line_height(px(theme::TEXT_BASE * 1.35))
        .text_color(theme::text_secondary())
        .child(text)
}
