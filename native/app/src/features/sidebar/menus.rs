//! Right-click menus on sidebar rows (`SidebarContextMenu.tsx`).

use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::{div, AnyElement, Entity, IntoElement, ParentElement};
use playhead_model::playlist_format::PlaylistFormat;

use super::groups::GroupContext;
use super::item::SidebarItem;
use super::view::{Sidebar, SidebarEvent};

fn emit(
    sidebar: &Entity<Sidebar>,
    event: SidebarEvent,
) -> impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static {
    let sidebar = sidebar.clone();
    move |_, _, cx| sidebar.update(cx, |_, cx| cx.emit(event.clone()))
}

pub fn folder_menu(item: SidebarItem, id: &str, context: &GroupContext) -> AnyElement {
    let sidebar = context.sidebar.clone();
    let id = id.to_string();
    div()
        .child(item)
        .context_menu(move |menu, _, _| {
            menu.item(
                PopupMenuItem::new("Remove folder from Playhead")
                    .on_click(emit(&sidebar, SidebarEvent::RemoveFolder(id.clone()))),
            )
        })
        .into_any_element()
}

pub fn playlist_menu(item: SidebarItem, id: &str, context: &GroupContext) -> AnyElement {
    let sidebar = context.sidebar.clone();
    let id = id.to_string();
    div()
        .child(item)
        .context_menu(move |menu, window, cx| {
            let export_sidebar = sidebar.clone();
            let export_id = id.clone();
            menu.item(
                PopupMenuItem::new("Rename Playlist")
                    .on_click(emit(&sidebar, SidebarEvent::RenamePlaylist(id.clone()))),
            )
            .submenu("Export Playlist", window, cx, move |menu, _, _| {
                PlaylistFormat::EXPORT.iter().fold(menu, |menu, format| {
                    menu.item(PopupMenuItem::new(format.label()).on_click(emit(
                        &export_sidebar,
                        SidebarEvent::ExportPlaylist(export_id.clone(), *format),
                    )))
                })
            })
            .separator()
            .item(
                PopupMenuItem::new("Delete Playlist")
                    .on_click(emit(&sidebar, SidebarEvent::DeletePlaylist(id.clone()))),
            )
        })
        .into_any_element()
}

pub fn smart_playlist_menu(item: SidebarItem, id: &str, context: &GroupContext) -> AnyElement {
    let sidebar = context.sidebar.clone();
    let id = id.to_string();
    div()
        .child(item)
        .context_menu(move |menu, _, _| {
            menu.item(
                PopupMenuItem::new("Edit Smart Playlist")
                    .on_click(emit(&sidebar, SidebarEvent::EditSmartPlaylist(id.clone()))),
            )
            .separator()
            .item(PopupMenuItem::new("Delete Smart Playlist").on_click(emit(
                &sidebar,
                SidebarEvent::DeleteSmartPlaylist(id.clone()),
            )))
        })
        .into_any_element()
}

pub fn tag_menu(item: SidebarItem, id: &str, context: &GroupContext) -> AnyElement {
    let sidebar = context.sidebar.clone();
    let id = id.to_string();
    div()
        .child(item)
        .context_menu(move |menu, _, _| {
            menu.item(
                PopupMenuItem::new("Rename Tag")
                    .on_click(emit(&sidebar, SidebarEvent::RenameTag(id.clone()))),
            )
            .separator()
            .item(
                PopupMenuItem::new("Delete Tag")
                    .on_click(emit(&sidebar, SidebarEvent::DeleteTag(id.clone()))),
            )
        })
        .into_any_element()
}
