//! A titled, collapsible sidebar section whose actions show on hover. The label is a muted
//! caption, in line with the rows' icons.

use gpui_kit::{
    div, prelude::*, px, AnyElement, App, ClickEvent, ElementId, Entity, IntoElement, MouseButton,
    ParentElement, RenderOnce, SharedString, Styled, Window,
};
use playhead_model::settings::SidebarGroupId;

use super::view::Sidebar;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::disclosure::Disclosure;
use crate::widgets::drag_pill::DragPill;
use crate::widgets::icon::{icon, Icon};
use crate::widgets::tooltip::{tooltip_fixed, Side};

/// A section being dragged dims to this.
const DRAGGING_OPACITY: f32 = 0.55;
/// The caret's box centres on the caption's line box, which sits it above the letters; this
/// drops it onto them.
const CARET_DROP: f32 = 1.5;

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
        let use_native = crate::window::native_layers::SUPPORTED;
        let actions = self.actions.into_iter().map(|action| {
            let GroupAction {
                label,
                icon: name,
                handler,
            } = action;
            let lit = SharedString::from(format!("sidebar-action-{label}"));
            let mut action = div()
                .id(ElementId::Name(label.into()))
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .size(px(theme::SPACE_7))
                .rounded(px(theme::RADIUS_XS))
                .text_color(theme::muted());
            if use_native {
                action = crate::window::native_layers::control_hover(
                    action,
                    crate::window::native_layers::HoverScope::Sidebar,
                    theme::RADIUS_XS,
                )
                .child(icon(name, 14.0, theme::muted()));
            } else {
                action = action
                    .group(lit.clone())
                    .hover(|s| s.bg(theme::hover_tint()).text_color(theme::ink()))
                    .child(
                        icon(name, 14.0, theme::muted())
                            .group_hover(lit, |s| s.text_color(theme::ink())),
                    );
            }
            let action = action.on_click(move |event, window, cx| {
                cx.stop_propagation();
                handler(event, window, cx);
            });
            tooltip_fixed(action, label, Side::Top, 7.0)
        });
        let title = self.title;
        let title_group = SharedString::from(format!("sidebar-title-{}", self.id));
        let mut header = div().id("header");
        let mut section = div().id(ElementId::Name(self.id.clone()));
        if let Some((id, sidebar)) = self.reorder {
            // The sidebar moves the window when dragged; its group headers do not (`no-drag`).
            // The whole header drags to reorder, but keeps the arrow: its title and actions are
            // buttons, and a hand over them read as if they only moved.
            header = header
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
        let mut title_button = div()
            .id("title")
            .relative()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_2))
            .px(px(theme::SPACE_2))
            .py(px(theme::SPACE_1))
            .ml(px(-theme::SPACE_2))
            .my(px(-theme::SPACE_1))
            .rounded(px(theme::RADIUS_XS))
            .text_style(TextStyle::Caption)
            .text_color(theme::muted());
        let caret = icon(
            if self.collapsed {
                Icon::ChevronRight
            } else {
                Icon::ChevronDown
            },
            12.0,
            theme::muted(),
        )
        .relative()
        .top(px(CARET_DROP));
        if use_native {
            title_button = crate::window::native_layers::control_hover(
                title_button,
                crate::window::native_layers::HoverScope::Sidebar,
                theme::RADIUS_XS,
            )
            .child(self.title)
            .child(caret);
        } else {
            title_button = title_button
                .group(title_group.clone())
                .hover(|s| s.text_color(theme::ink()))
                .child(self.title)
                .child(caret.group_hover(title_group, |s| s.text_color(theme::ink())));
        }
        let actions_bar = div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_1))
            .my(px(-theme::SPACE_2))
            .mr(px(-theme::SPACE_2))
            .map(|bar| {
                if use_native {
                    // Keep group actions quietly visible on macOS so sweeping vertically across
                    // Folders, Playlists and Tags never triggers full-window GPUI redraws.
                    bar.opacity(0.65)
                } else {
                    bar.opacity(0.0).group_hover(group.clone(), |s| s.opacity(1.0))
                }
            })
            .children(actions);
        section
            .when(!use_native, |section| section.group(group))
            .when(self.dragging, |section| section.opacity(DRAGGING_OPACITY))
            .flex()
            .flex_col()
            .child(
                header
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt(px(theme::SPACE_6))
                    .pb(px(theme::SPACE_2))
                    .px(px(theme::SPACE_4))
                    .child(
                        title_button
                            .on_click(move |event, window, cx| on_toggle(event, window, cx)),
                    )
                    .child(actions_bar),
            )
            .children(
                self.disclosure.render(
                    group_id,
                    !self.collapsed,
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(theme::SPACE_1))
                        .children(self.children),
                    cx,
                ),
            )
    }
}
