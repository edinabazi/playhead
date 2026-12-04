//! A titled, collapsible sidebar section (`SidebarGroup.tsx`) whose actions show on hover.

use gpui_kit::{
    div, prelude::*, px, AnyElement, App, ClickEvent, ElementId, Entity, IntoElement, MouseButton,
    ParentElement, RenderOnce, SharedString, Styled, Window,
};
use playhead_model::settings::SidebarGroupId;

use super::view::Sidebar;
use crate::theme;
use crate::widgets::disclosure::Disclosure;
use crate::widgets::drag_pill::DragPill;
use crate::widgets::icon::{icon, Icon};

/// A group header being dragged to reorder the sidebar.
#[derive(Clone, Copy, Debug)]
pub struct DraggedGroup(pub SidebarGroupId);

type Handler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

pub struct GroupAction {
    pub label: &'static str,
    pub icon: Icon,
    pub handler: Handler,
}

impl GroupAction {
    pub fn new(
        label: &'static str,
        icon: Icon,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            label,
            icon,
            handler: Box::new(handler),
        }
    }
}

#[derive(IntoElement)]
pub struct SidebarGroup {
    id: SharedString,
    title: &'static str,
    collapsed: bool,
    on_toggle: Handler,
    actions: Vec<GroupAction>,
    children: Vec<AnyElement>,
    reorder: Option<(SidebarGroupId, Entity<Sidebar>)>,
    dragging: bool,
    disclosure: Disclosure,
}

impl SidebarGroup {
    pub fn new(
        id: &'static str,
        title: &'static str,
        collapsed: bool,
        on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            title,
            collapsed,
            on_toggle: Box::new(on_toggle),
            actions: Vec::new(),
            children: Vec::new(),
            reorder: None,
            dragging: false,
            disclosure: Disclosure::default(),
        }
    }

    /// Lets the header be dragged to reorder the groups (`SidebarGroup` `draggable`).
    pub fn reorderable(
        mut self,
        id: SidebarGroupId,
        sidebar: Entity<Sidebar>,
        dragging: bool,
    ) -> Self {
        self.reorder = Some((id, sidebar));
        self.dragging = dragging;
        self
    }

    pub fn disclosure(mut self, disclosure: Disclosure) -> Self {
        self.disclosure = disclosure;
        self
    }

    /// Actions in display order; Electron puts secondary actions before the main one.
    pub fn action(mut self, action: GroupAction) -> Self {
        self.actions.push(action);
        self
    }
}

impl ParentElement for SidebarGroup {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SidebarGroup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let group = SharedString::from(format!("sidebar-group-{}", self.id));
        let group_id = SharedString::from(format!("sidebar-disclosure-{}", self.id));
        let on_toggle = self.on_toggle;
        let actions = self.actions.into_iter().map(|action| {
            let GroupAction {
                label,
                icon: name,
                handler,
            } = action;
            div()
                .id(ElementId::Name(label.into()))
                .text_color(theme::text_secondary())
                .hover(|s| s.text_color(theme::foreground()))
                .child(icon(name, 15.0, theme::text_secondary()))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(label).build(window, cx)
                })
                .on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    handler(event, window, cx);
                })
        });
        let title = self.title;
        let mut header = div().id("header");
        let mut section = div().id(ElementId::Name(self.id.clone()));
        if let Some((id, sidebar)) = self.reorder {
            // The sidebar moves the window when dragged; its group headers do not (`no-drag`).
            header = header
                .cursor_grab()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_drag(DraggedGroup(id), move |_, grab, _, cx| {
                    cx.new(|_| DragPill::new(Icon::GripVertical, title.into(), grab))
                });
            section = section.on_drag_move(
                move |event: &gpui_kit::DragMoveEvent<DraggedGroup>, _, cx| {
                    let bounds = event.bounds;
                    let pointer = event.event.position;
                    if !bounds.contains(&pointer) {
                        return;
                    }
                    let DraggedGroup(dragged) = *event.drag(cx);
                    let after = pointer.y > bounds.center().y;
                    sidebar.update(cx, |sidebar, cx| {
                        sidebar.drag_group_over(dragged, id, after, cx)
                    });
                },
            );
        }
        section
            .group(group.clone())
            .when(self.dragging, |section| section.opacity(0.55))
            .flex()
            .flex_col()
            .child(
                header
                    .flex()
                    .min_h(px(24.0))
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("title")
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .text_size(px(theme::TEXT_SM))
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .line_height(px(theme::TEXT_SM * 1.35))
                            .text_color(theme::text_tertiary())
                            .child(self.title)
                            .child(icon(
                                if self.collapsed {
                                    Icon::ChevronRight
                                } else {
                                    Icon::ChevronDown
                                },
                                12.0,
                                theme::text_tertiary(),
                            ))
                            .on_click(move |event, window, cx| on_toggle(event, window, cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .opacity(0.0)
                            .group_hover(group, |s| s.opacity(1.0))
                            .children(actions),
                    ),
            )
            // `SidebarDisclosure`'s body: `flex flex-col gap-1 pt-1`.
            .children(
                self.disclosure.render(
                    group_id,
                    !self.collapsed,
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .pt(px(4.0))
                        .children(self.children),
                    cx,
                ),
            )
    }
}
