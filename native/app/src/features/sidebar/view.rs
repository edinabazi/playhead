//! The sidebar view (`Sidebar.tsx`): header, then the Library/Folders, Playlists and Tags groups in
//! the saved order. Actions that need a dialog are emitted for the app to handle.

use std::collections::HashSet;

use gpui_kit::{
    div, prelude::*, px, App, Context, Entity, EventEmitter, IntoElement, ParentElement, Render,
    Styled, Subscription, Window,
};
use playhead_model::playlist_format::PlaylistFormat;
use playhead_model::settings::SidebarGroupId;

use super::groups::{self, GroupContext};
use super::SidebarHeader;
use crate::features::queue::QueuePanel;
use crate::stores::LibraryStore;
use crate::theme;

#[derive(Clone, Debug, PartialEq)]
pub enum SidebarEvent {
    AddFolder,
    CreatePlaylist,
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
    OpenSearch,
    OpenSettings,
    ToggleQueue,
}

pub struct Sidebar {
    library: Entity<LibraryStore>,
    collapsed: HashSet<SidebarGroupId>,
    queue: Entity<QueuePanel>,
    _observe: Subscription,
}

impl EventEmitter<SidebarEvent> for Sidebar {}

impl Sidebar {
    pub fn new(
        library: Entity<LibraryStore>,
        queue: Entity<QueuePanel>,
        cx: &mut Context<Self>,
    ) -> Self {
        let observe = cx.observe(&library, |_, _, cx| cx.notify());
        Self {
            library,
            collapsed: HashSet::new(),
            queue,
            _observe: observe,
        }
    }

    pub fn toggle_group(&mut self, group: SidebarGroupId, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&group) {
            self.collapsed.insert(group);
        }
        cx.notify();
    }

    pub fn is_collapsed(&self, group: SidebarGroupId) -> bool {
        self.collapsed.contains(&group)
    }
}

/// Electron's `normalizeSidebarGroupOrder`: known ids once each, missing ones appended.
fn group_order(saved: &[SidebarGroupId]) -> Vec<SidebarGroupId> {
    let mut order: Vec<SidebarGroupId> = Vec::new();
    for id in saved.iter().chain(SidebarGroupId::DEFAULT_ORDER.iter()) {
        if !order.contains(id) {
            order.push(*id);
        }
    }
    order
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sidebar = cx.entity();
        let library = self.library.clone();
        let queue_open = library.read(cx).shell().settings.session.queue.panel_open;
        let header_target = sidebar.clone();
        let header = SidebarHeader::new(queue_open, move |event, _: &mut Window, cx: &mut App| {
            header_target.update(cx, |_, cx| cx.emit(event));
        });
        // The queue takes the groups' place under the same header (`QueueSidebar.tsx`).
        if queue_open {
            return div()
                .flex()
                .flex_col()
                .size_full()
                .child(header)
                .child(self.queue.clone())
                .into_any_element();
        }
        let order = group_order(
            &library
                .read(cx)
                .shell()
                .settings
                .session
                .sidebar_group_order,
        );
        let context = GroupContext {
            sidebar: sidebar.clone(),
            library,
        };
        let groups = order
            .into_iter()
            // SoundCloud shows only when connected, which lands with the integrations (M6).
            .filter(|id| *id != SidebarGroupId::Soundcloud)
            .map(|id| groups::render(id, self.is_collapsed(id), &context, cx))
            .collect::<Vec<_>>();
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(
                div()
                    .id("sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .mt(px(theme::SIDEBAR_GROUP_GAP))
                    .mx(px(-8.0))
                    .px(px(8.0))
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(theme::SIDEBAR_GROUP_GAP))
                            .pb(px(8.0))
                            .children(groups),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_keeps_saved_ids_once_and_appends_missing() {
        let saved = [
            SidebarGroupId::Tags,
            SidebarGroupId::Tags,
            SidebarGroupId::Library,
        ];
        assert_eq!(
            group_order(&saved),
            vec![
                SidebarGroupId::Tags,
                SidebarGroupId::Library,
                SidebarGroupId::Playlists,
                SidebarGroupId::Soundcloud
            ]
        );
    }
}
