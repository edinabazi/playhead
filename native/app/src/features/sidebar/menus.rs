//! Right-click menus on sidebar rows (`SidebarContextMenu.tsx`): a 248 px `Dropdown` at the
//! pointer, no separators, Export opening a `w-48` submenu of formats.

use gpui_kit::{
    div, AnyElement, App, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
};
use playhead_model::playlist_format::PlaylistFormat;

use super::groups::GroupContext;
use super::item::SidebarItem;
use super::view::{Sidebar, SidebarEvent};
use crate::widgets::menu::{self, MenuItem, MenuMotion, MenuSpec, Placement};
use crate::widgets::Icon;

fn emit(sidebar: &Entity<Sidebar>, icon: Icon, label: &str, event: SidebarEvent) -> MenuItem {
    let sidebar = sidebar.clone();
    MenuItem::new(icon, label.to_string())
        .on_select(move |_, cx| sidebar.update(cx, |_, cx| cx.emit(event.clone())))
}

/// `item` with `build`'s menu on right-click.
fn with_menu(
    item: SidebarItem,
    owner: String,
    build: impl Fn(&App) -> MenuSpec + Clone + 'static,
) -> AnyElement {
    div()
        .child(item)
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            let build = build.clone();
            menu::open(
                owner.clone(),
                Placement::Pointer(event.position),
                MenuMotion::None,
                build,
                window,
                cx,
            );
        })
        .into_any_element()
}

pub fn folder_menu(item: SidebarItem, id: &str, context: &GroupContext) -> AnyElement {
    let (sidebar, id) = (context.sidebar.clone(), id.to_string());
    with_menu(item, format!("folder-menu-{id}"), move |_| {
        MenuSpec::new(248.0).item(emit(
            &sidebar,
            Icon::X,
            "Remove folder from Playhead",
            SidebarEvent::RemoveFolder(id.clone()),
        ))
    })
}

pub fn playlist_menu(item: SidebarItem, id: &str, context: &GroupContext) -> AnyElement {
    let (sidebar, id) = (context.sidebar.clone(), id.to_string());
    with_menu(item, format!("playlist-menu-{id}"), move |_| {
        let (export_sidebar, export_id) = (sidebar.clone(), id.clone());
        MenuSpec::new(248.0)
            .item(emit(
                &sidebar,
                Icon::Pencil,
                "Rename Playlist",
                SidebarEvent::RenamePlaylist(id.clone()),
            ))
            .item(
                MenuItem::new(Icon::Download, "Export Playlist").submenu(move |_| {
                    MenuSpec::new(192.0).items(PlaylistFormat::EXPORT.iter().map(|format| {
                        let event = SidebarEvent::ExportPlaylist(export_id.clone(), *format);
                        emit(&export_sidebar, Icon::ListMusic, format.label(), event)
                    }))
                }),
            )
            .item(emit(
                &sidebar,
                Icon::Trash,
                "Delete Playlist",
                SidebarEvent::DeletePlaylist(id.clone()),
            ))
    })
}

pub fn smart_playlist_menu(item: SidebarItem, id: &str, context: &GroupContext) -> AnyElement {
    let (sidebar, id) = (context.sidebar.clone(), id.to_string());
    with_menu(item, format!("smart-menu-{id}"), move |_| {
        MenuSpec::new(248.0)
            .item(emit(
                &sidebar,
                Icon::ListFilter,
                "Edit Smart Playlist",
                SidebarEvent::EditSmartPlaylist(id.clone()),
            ))
            .item(emit(
                &sidebar,
                Icon::Trash,
                "Delete Smart Playlist",
                SidebarEvent::DeleteSmartPlaylist(id.clone()),
            ))
    })
}

pub fn tag_menu(item: SidebarItem, id: &str, context: &GroupContext) -> AnyElement {
    let (sidebar, id) = (context.sidebar.clone(), id.to_string());
    with_menu(item, format!("tag-menu-{id}"), move |_| {
        MenuSpec::new(248.0)
            .item(emit(
                &sidebar,
                Icon::Pencil,
                "Rename Tag",
                SidebarEvent::RenameTag(id.clone()),
            ))
            .item(emit(
                &sidebar,
                Icon::Trash,
                "Delete Tag",
                SidebarEvent::DeleteTag(id.clone()),
            ))
    })
}

pub fn soundcloud_playlist_menu(
    item: SidebarItem,
    id: &str,
    context: &GroupContext,
) -> AnyElement {
    let (sidebar, id) = (context.sidebar.clone(), id.to_string());
    with_menu(item, format!("sc-playlist-menu-{id}"), move |_| {
        MenuSpec::new(248.0)
            .item(emit(
                &sidebar,
                Icon::Pencil,
                "Rename Playlist",
                SidebarEvent::RenameSoundCloudPlaylist(id.clone()),
            ))
            .item(emit(
                &sidebar,
                Icon::Trash,
                "Delete Playlist",
                SidebarEvent::DeleteSoundCloudPlaylist(id.clone()),
            ))
    })
}
