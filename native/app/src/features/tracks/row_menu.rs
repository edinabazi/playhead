//! The track row menu (`TrackRowMenu.tsx`), shared by right-click and the row's "…" button.

use std::rc::Rc;

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::{Context, Entity, SharedString, Window};

use super::track_list::{RowAction, TrackList};

/// What the menu needs to know about the row and the library, captured at render time.
#[derive(Clone)]
pub struct RowMenuState {
    /// The selection when the row is part of it, otherwise just the row.
    pub track_ids: Vec<String>,
    pub track_id: String,
    pub playlists: Rc<Vec<(String, SharedString)>>,
    pub tags: Rc<Vec<(String, SharedString)>>,
    pub in_playlist: Option<String>,
    pub in_tag: Option<String>,
    pub file_actions: bool,
    pub library_mode: bool,
}

fn item(
    list: &Entity<TrackList>,
    label: impl Into<SharedString>,
    action: RowAction,
) -> PopupMenuItem {
    let list = list.clone();
    PopupMenuItem::new(label)
        .on_click(move |_, _, cx| list.update(cx, |list, cx| list.run(action.clone(), cx)))
}

pub fn build(
    menu: PopupMenu,
    list: &Entity<TrackList>,
    state: &RowMenuState,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let ids = state.track_ids.clone();
    let mut menu = menu
        .item(item(list, "Play Next", RowAction::PlayNext(ids.clone())))
        .item(item(list, "Play Later", RowAction::PlayLater(ids.clone())))
        .separator();
    let (playlist_list, playlist_ids, playlists) =
        (list.clone(), ids.clone(), state.playlists.clone());
    menu = menu.submenu("Add to Playlist", window, cx, move |menu, _, _| {
        let menu = playlists.iter().fold(menu, |menu, (id, name)| {
            menu.item(item(
                &playlist_list,
                name.clone(),
                RowAction::AddToPlaylist(playlist_ids.clone(), id.clone()),
            ))
        });
        let menu = if playlists.is_empty() {
            menu
        } else {
            menu.separator()
        };
        menu.item(item(
            &playlist_list,
            "Create Playlist",
            RowAction::CreatePlaylist(playlist_ids.clone()),
        ))
    });
    let (tag_list, tag_ids, tags) = (list.clone(), ids.clone(), state.tags.clone());
    menu = menu.submenu("Add Tag", window, cx, move |menu, _, _| {
        let menu = tags.iter().fold(menu, |menu, (id, name)| {
            menu.item(item(
                &tag_list,
                name.clone(),
                RowAction::AddToTag(tag_ids.clone(), id.clone()),
            ))
        });
        let menu = if tags.is_empty() {
            menu
        } else {
            menu.separator()
        };
        menu.item(item(
            &tag_list,
            "Create Tag",
            RowAction::CreateTag(tag_ids.clone()),
        ))
    });
    if let Some(playlist) = &state.in_playlist {
        menu = menu.item(item(
            list,
            "Remove from Playlist",
            RowAction::RemoveFromPlaylist(ids.clone(), playlist.clone()),
        ));
    }
    if let Some(tag) = &state.in_tag {
        menu = menu.item(item(
            list,
            "Remove from Tag",
            RowAction::RemoveFromTag(ids.clone(), tag.clone()),
        ));
    }
    if state.track_ids.len() <= 1 && state.file_actions {
        menu = menu.separator();
        if state.library_mode {
            menu = menu
                .item(item(
                    list,
                    "View Artist",
                    RowAction::ViewArtist(state.track_id.clone()),
                ))
                .item(item(
                    list,
                    "View Album",
                    RowAction::ViewAlbum(state.track_id.clone()),
                ))
                .separator();
        }
        menu = menu
            .item(item(
                list,
                file_manager_label(),
                RowAction::ShowInFolder(state.track_id.clone()),
            ))
            .item(item(
                list,
                "Metadata",
                RowAction::Metadata(state.track_id.clone()),
            ));
    }
    menu
}

fn file_manager_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Show in Finder"
    } else if cfg!(target_os = "windows") {
        "Show in Explorer"
    } else {
        "Show in File Manager"
    }
}
