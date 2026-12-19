//! The sidebar view: header, then the Library/Folders, Playlists and Tags groups in the saved
//! order, with one pill under the selected row. Actions that need a dialog are emitted for the
//! app to handle.

use std::collections::{HashMap, HashSet};

use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::{
    div, prelude::*, px, App, Context, Entity, EventEmitter, IntoElement, ParentElement, Render,
    ScrollHandle, Styled, Subscription, Window,
};
use playhead_model::playlist_format::PlaylistFormat;
use playhead_model::settings::SidebarGroupId;
use playhead_model::sidebar;

use super::group::DraggedGroup;
use super::groups::{self, GroupContext};
use crate::widgets::pill::SelectionPill;
use super::SidebarHeader;
use crate::features::queue::{QueueEvent, QueuePanel};
use crate::stores::{IntegrationsStore, LibraryStore, UpdateStatus, UpdaterStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::disclosure::Disclosure;
use crate::widgets::motion;
use crate::widgets::{Button, ButtonVariant};
use crate::window::no_drag;

#[derive(Clone, Debug, PartialEq)]
pub enum SidebarEvent {
    AddFolder,
    CreatePlaylist,
    SaveQueueAsPlaylist(Vec<String>),
    CreateSmartPlaylist,
    ImportPlaylist,
    CreateTag,
    RemoveFolder(String),
    RenamePlaylist(String),
    ExportPlaylist(String, PlaylistFormat),
    DeletePlaylist(String),
    EditSmartPlaylist(String),
    DeleteSmartPlaylist(String),
    RenameTag(String),
    DeleteTag(String),
    CreateSoundCloudPlaylist,
    RenameSoundCloudPlaylist(String),
    DeleteSoundCloudPlaylist(String),
    OpenSearch,
    OpenSettings,
    ToggleQueue,
}

pub struct Sidebar {
    library: Entity<LibraryStore>,
    integrations: Entity<IntegrationsStore>,
    updater: Entity<UpdaterStore>,
    collapsed: HashSet<SidebarGroupId>,
    /// Each group's open/close animation (`SidebarDisclosure`).
    disclosures: HashMap<SidebarGroupId, Disclosure>,
    queue: Entity<QueuePanel>,
    /// The group order while a group header is dragged; saved when the drag ends.
    drag_order: Option<Vec<SidebarGroupId>>,
    dragged_group: Option<SidebarGroupId>,
    scroll: ScrollHandle,
    pill: SelectionPill,
    _observe: [Subscription; 4],
}

impl EventEmitter<SidebarEvent> for Sidebar {}

impl Sidebar {
    pub fn new(
        library: Entity<LibraryStore>,
        integrations: Entity<IntegrationsStore>,
        updater: Entity<UpdaterStore>,
        queue: Entity<QueuePanel>,
        cx: &mut Context<Self>,
    ) -> Self {
        let observe = [
            cx.observe(&library, |_, _, cx| cx.notify()),
            cx.observe(&integrations, |_, _, cx| cx.notify()),
            cx.observe(&updater, |_, _, cx| cx.notify()),
            cx.subscribe(&queue, |_, _, event: &QueueEvent, cx| {
                let QueueEvent::SaveAsPlaylist(ids) = event;
                cx.emit(SidebarEvent::SaveQueueAsPlaylist(ids.clone()));
            }),
        ];
        Self {
            library,
            integrations,
            updater,
            collapsed: HashSet::new(),
            disclosures: HashMap::new(),
            queue,
            drag_order: None,
            dragged_group: None,
            scroll: ScrollHandle::new(),
            pill: SelectionPill::default(),
            _observe: observe,
        }
    }

    pub fn toggle_group(&mut self, group: SidebarGroupId, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&group) {
            self.collapsed.insert(group);
        }
        self.disclosures.entry(group).or_default().toggled();
        cx.notify();
    }

    fn saved_order(&self, cx: &App) -> Vec<SidebarGroupId> {
        let saved = &self.library.read(cx).shell().settings.session;
        sidebar::group_order(&saved.sidebar_group_order)
    }

    /// A dragged group header is over `target`'s upper or lower half.
    pub fn drag_group_over(
        &mut self,
        dragged: SidebarGroupId,
        target: SidebarGroupId,
        after: bool,
        cx: &mut Context<Self>,
    ) {
        self.dragged_group = Some(dragged);
        let current = self
            .drag_order
            .clone()
            .unwrap_or_else(|| self.saved_order(cx));
        let next = sidebar::move_group(&current, dragged, target, after);
        if self.drag_order.as_ref() != Some(&next) {
            self.drag_order = Some(next);
            cx.notify();
        }
    }

    /// Saves the order the drag left, wherever the pointer was let go (`onDragEnd`).
    pub fn finish_group_drag(&mut self, cx: &mut Context<Self>) {
        self.dragged_group = None;
        let Some(order) = self.drag_order.take() else {
            return;
        };
        if order != self.saved_order(cx) {
            self.library.update(cx, |library, cx| {
                library.update_session(cx, |shell| {
                    shell.settings.session.sidebar_group_order = order
                })
            });
        }
        cx.notify();
    }

    pub fn is_collapsed(&self, group: SidebarGroupId) -> bool {
        self.collapsed.contains(&group)
    }

    pub fn queue_bars(&self, cx: &App) -> crate::features::tracks::ActiveBarsSlot {
        self.queue.read(cx).active_bars()
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sidebar = cx.entity();
        let library = self.library.clone();
        let queue_open = library.read(cx).shell().settings.session.queue.panel_open;
        let header_target = sidebar.clone();
        let header = SidebarHeader::new(queue_open, move |event, _: &mut Window, cx: &mut App| {
            header_target.update(cx, |_, cx| cx.emit(event));
        });
        if !queue_open {
            self.queue.read(cx).active_bars().clear();
        }
        // The queue takes the groups' place under the same header (`QueueSidebar.tsx`).
        if queue_open {
            crate::window::native_layers::host(window, cx).update(cx, |host, _| {
                host.clear_pill(crate::window::native_layers::PillSlot::Sidebar);
            });
            return div()
                .flex()
                .flex_col()
                .size_full()
                .child(header)
                .child(
                    no_drag(div())
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .child(self.queue.clone()),
                )
                .into_any_element();
        }
        if self.drag_order.is_some() && !cx.has_active_drag() {
            cx.defer_in(window, |this, _, cx| this.finish_group_drag(cx));
        }
        let order = self
            .drag_order
            .clone()
            .unwrap_or_else(|| self.saved_order(cx));
        let show_soundcloud = library.read(cx).shell().settings.soundcloud.enabled
            && self.integrations.read(cx).soundcloud().connected;
        let reduced = motion::reduced(cx);
        let context = GroupContext {
            sidebar: sidebar.clone(),
            library,
            integrations: self.integrations.clone(),
            dragged: self.dragged_group,
            disclosures: self.disclosures.clone(),
            pill: self
                .pill
                .probe_native(crate::window::native_layers::PillSlot::Sidebar, !reduced),
        };
        let groups = order
            .into_iter()
            .filter(|id| *id != SidebarGroupId::Soundcloud || show_soundcloud)
            .map(|id| groups::render(id, self.is_collapsed(id), &context, cx))
            .collect::<Vec<_>>();
        let probe = context.pill.container();
        let has_active = context.library.read(cx).shell().selected_source.is_some();
        let pill = self.pill.render_or_native(
            crate::window::native_layers::PillSlot::Sidebar,
            has_active,
            motion::now(),
            window,
            cx,
            reduced,
        );
        let update_footer = match self.updater.read(cx).status().clone() {
            UpdateStatus::Downloading { version, progress } => Some(
                no_drag(div())
                    .flex_none()
                    .pt(px(theme::SPACE_2))
                    .pb(px(theme::SPACE_3))
                    .px(px(theme::SPACE_2))
                    .child(
                        div()
                            .rounded(px(theme::RADIUS_MD))
                            .border_1()
                            .border_color(theme::hairline())
                            .bg(theme::wash_tint())
                            .px(px(theme::SPACE_3))
                            .py(px(theme::SPACE_2))
                            .text_style(TextStyle::Caption)
                            .text_color(theme::muted())
                            .child(format!("Downloading v{version} ({progress}%)")),
                    ),
            ),
            UpdateStatus::Ready { info, file } => {
                let updater = self.updater.clone();
                let label = if file.is_some() {
                    format!("Update to v{}", info.version)
                } else {
                    format!("Download v{}", info.version)
                };
                Some(
                    no_drag(div())
                        .flex_none()
                        .pt(px(theme::SPACE_2))
                        .pb(px(theme::SPACE_3))
                        .px(px(theme::SPACE_2))
                        .child(
                            Button::new("sidebar-update", label)
                                .variant(ButtonVariant::Primary)
                                .on_click(move |_, _, cx| {
                                    updater.update(cx, |u, cx| u.install_or_open(cx))
                                }),
                        ),
                )
            }
            _ => None,
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(crate::window::native_layers::begin_hover_scope(
                crate::window::native_layers::HoverScope::Sidebar,
            ))
            .child(header)
            .child(
                div()
                    .id("sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .on_drop(
                        cx.listener(|this, _: &DraggedGroup, _, cx| this.finish_group_drag(cx)),
                    )
                    // The groups are `no-drag` in Electron; the space below them still moves
                    // the window.
                    .child(
                        no_drag(div())
                            .relative()
                            .flex()
                            .flex_col()
                            .pb(px(theme::SPACE_6))
                            .child(probe)
                            .children(pill)
                            .children(groups),
                    ),
            )
            .child(Scrollbar::vertical(&self.scroll).mode(ScrollbarMode::Always))
            .children(update_footer)
            .into_any_element()
    }
}
