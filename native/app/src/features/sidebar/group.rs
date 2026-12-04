//! A titled, collapsible sidebar section (`SidebarGroup.tsx`) whose actions show on hover.

use gpui_kit::{
    div, prelude::*, px, AnyElement, App, ClickEvent, ElementId, IntoElement, ParentElement,
    RenderOnce, SharedString, Styled, Window,
};

use crate::theme;
use crate::widgets::icon::{icon, Icon};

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
        }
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
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let group = SharedString::from(format!("sidebar-group-{}", self.id));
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
                .cursor_pointer()
                .child(icon(name, 15.0, theme::text_secondary()))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(label).build(window, cx)
                })
                .on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    handler(event, window, cx);
                })
        });
        div()
            .id(ElementId::Name(self.id.clone()))
            .group(group.clone())
            .flex()
            .flex_col()
            .child(
                div()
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
                            .cursor_pointer()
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
            .when(!self.collapsed, |section| section.children(self.children))
    }
}
