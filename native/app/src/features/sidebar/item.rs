//! One sidebar row: icon, label, an optional disclosure chevron and a count. 40 px tall; the
//! selected row is medium weight over the sidebar's travelling pill.

use gpui_kit::{
    div, prelude::*, px, App, ClickEvent, ElementId, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};

use crate::widgets::pill::PillProbe;
use crate::features::tracks::DraggedTracks;
use crate::theme::{self, TextStyle, TypeStyled};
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
    pill: Option<PillProbe>,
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
            pill: None,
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

    /// Measures the row for the sidebar's pill while it is selected.
    pub fn pill(mut self, probe: &PillProbe) -> Self {
        self.pill = Some(probe.clone());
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
        let active = self.active;
        let group = SharedString::from(format!("sidebar-item-{:?}", self.id));
        let key = format!("{:?}", self.id);
        // Nested folders step in by an icon's width per level.
        let indent = theme::SPACE_4 + self.depth as f32 * theme::SPACE_6;
        let icon_color = if active { theme::ink() } else { theme::muted() };
        let mut row = div()
            .id(self.id)
            .group(group.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(theme::SPACE_4))
            .h(px(theme::ROW_SIDEBAR))
            .pl(px(indent))
            .pr(px(theme::SPACE_4))
            .rounded(px(theme::RADIUS_SM))
            .text_style(if active {
                TextStyle::BodyMedium
            } else {
                TextStyle::Body
            })
            .text_color(theme::ink())
            // The selected row's wash is the sidebar's travelling pill; without one, its own.
            .when(active, |row| match &self.pill {
                Some(pill) => row.child(pill.row(key)),
                None => row.bg(theme::wash_tint()),
            })
            .when(!active, |row| {
                crate::window::native_layers::row_hover(
                    row,
                    crate::window::native_layers::HoverScope::Sidebar,
                )
            })
            .child(
                icon(self.icon, 16.0, icon_color)
                    .when(!cfg!(target_os = "macos"), |icon| {
                        icon.group_hover(group, |s| s.text_color(theme::ink()))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(theme::SPACE_2))
                    .child(div().min_w_0().truncate().child(self.label))
                    .when_some(
                        self.expanded.zip(self.on_toggle),
                        |row, (expanded, toggle)| {
                            row.child(
                                div()
                                    .id("disclosure")
                                    .relative()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .size(px(theme::SPACE_6))
                                    .rounded(px(theme::RADIUS_XS))
                                    .map(|button| {
                                        crate::window::native_layers::control_hover(
                                            button,
                                            crate::window::native_layers::HoverScope::Sidebar,
                                            theme::RADIUS_XS,
                                        )
                                    })
                                    .child(icon(
                                        if expanded {
                                            Icon::ChevronDown
                                        } else {
                                            Icon::ChevronRight
                                        },
                                        12.0,
                                        theme::muted(),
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
                        .text_style(TextStyle::Caption)
                        .text_color(theme::muted())
                        .child(detail),
                )
            });
        if let Some(handler) = self.on_click {
            row = row.on_click(handler);
        }
        if let Some(handler) = self.on_drop {
            row = row
                .drag_over::<DraggedTracks>(|style, _, _, _| style.bg(theme::wash_tint()))
                .on_drop(move |dragged: &DraggedTracks, window, cx| {
                    cx.stop_propagation();
                    handler(dragged, window, cx);
                });
        }
        row
    }
}

/// Muted text where a group has nothing to list, in line with the rows' labels.
pub fn sidebar_empty(text: &'static str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .h(px(theme::ROW_SIDEBAR))
        .px(px(theme::SPACE_4))
        .text_style(TextStyle::Footnote)
        .text_color(theme::muted())
        .child(text)
}
