//! The track row menu (`TrackRowMenu.tsx`), shared by right-click and the row's "…" button.

use gpui_kit::{App, Entity};
use playhead_model::records::{LibraryPlaylist, SourceType};
use playhead_model::settings::LibraryMode;

use super::track_list::{RowAction, TrackList};
use crate::widgets::menu::{MenuItem, MenuSpec};
use crate::widgets::Icon;

/// What the menu needs to know about the row, captured at render time. Playlists, tags, and
/// multi-row selections are read lazily when the menu actually opens.
#[derive(Clone)]
pub struct RowMenuState {
    pub track_id: String,
    pub in_playlist: Option<String>,
    pub in_soundcloud_playlist: Option<String>,
    pub in_tag: Option<String>,
    pub file_actions: bool,
    pub is_soundcloud: bool,
    pub library_mode: bool,
    /// Opened from the player: it's about the playing track alone, so there's no queueing it
    /// again, and it offers to show the track in the list instead.
    pub in_player: bool,
}

fn item(list: &Entity<TrackList>, icon: Icon, label: &str, action: RowAction) -> MenuItem {
    let list = list.clone();
    MenuItem::new(icon, label.to_string())
        .on_select(move |_, cx| list.update(cx, |list, cx| list.run(action.clone(), cx)))
}

/// A playlist or tag submenu: each one, checked when it holds every track (clicking toggles
/// membership), then "Create …".
fn collections(
    list: &Entity<TrackList>,
    ids: &[String],
    items: &[LibraryPlaylist],
    icon: Icon,
    add: fn(Vec<String>, String) -> RowAction,
    remove: fn(Vec<String>, String) -> RowAction,
    create: (&str, RowAction),
) -> MenuSpec {
    MenuSpec::new(208.0)
        .items(items.iter().map(|collection| {
            let holds_all = !ids.is_empty()
                && ids.iter().all(|id| collection.track_ids.contains(id));
            let action = if holds_all {
                remove(ids.to_vec(), collection.id.clone())
            } else {
                add(ids.to_vec(), collection.id.clone())
            };
            item(list, icon, &collection.name, action).checked(holds_all)
        }))
        .item(item(list, Icon::Plus, create.0, create.1))
}

pub fn spec(list: &Entity<TrackList>, state: &RowMenuState, cx: &App) -> MenuSpec {
    let ids = if state.in_player {
        vec![state.track_id.clone()]
    } else {
        list.read(cx).selection_for(&state.track_id, cx)
    };
    let shell = list.read(cx).library.read(cx).shell();
    let (playlists, tags) = (shell.playlists.clone(), shell.tags.clone());
    let mut menu = MenuSpec::new(224.0);
    menu = if state.in_player {
        menu.item(item(
            list,
            Icon::ListOrdered,
            "Show in List",
            RowAction::ShowInList(state.track_id.clone()),
        ))
    } else {
        menu.item(item(
            list,
            Icon::ListStart,
            "Play Next",
            RowAction::PlayNext(ids.clone()),
        ))
        .item(item(
            list,
            Icon::ListEnd,
            "Play Later",
            RowAction::PlayLater(ids.clone()),
        ))
    }
    .separator();
    let (playlist_list, playlist_ids) = (list.clone(), ids.clone());
    menu = menu.item(
        MenuItem::new(Icon::ListPlus, "Add to Playlist").submenu(move |_| {
            collections(
                &playlist_list,
                &playlist_ids,
                &playlists,
                Icon::ListMusic,
                RowAction::AddToPlaylist,
                RowAction::RemoveFromPlaylist,
                (
                    "Create Playlist",
                    RowAction::CreatePlaylist(playlist_ids.clone()),
                ),
            )
        }),
    );
    let (tag_list, tag_ids) = (list.clone(), ids.clone());
    menu = menu.item(MenuItem::new(Icon::Tag, "Add Tag").submenu(move |_| {
        collections(
            &tag_list,
            &tag_ids,
            &tags,
            Icon::Tag,
            RowAction::AddToTag,
            RowAction::RemoveFromTag,
            ("Create Tag", RowAction::CreateTag(tag_ids.clone())),
        )
    }));
    if let Some(playlist) = &state.in_playlist {
        let action = RowAction::RemoveFromPlaylist(ids.clone(), playlist.clone());
        menu = menu.item(item(list, Icon::X, "Remove from Playlist", action));
    }
    if let Some(tag) = &state.in_tag {
        let action = RowAction::RemoveFromTag(ids.clone(), tag.clone());
        menu = menu.item(item(list, Icon::X, "Remove from Tag", action));
    }
    if ids.len() == 1 && !shell.markers(&state.track_id).is_empty() {
        menu = menu.item(item(
            list,
            Icon::Trash,
            "Remove Cue Points",
            RowAction::RemoveCuePoints(state.track_id.clone()),
        ));
    }
    if state.is_soundcloud {
        let integrations = list.read(cx).integrations.read(cx);
        let connected = integrations.soundcloud().connected;
        let sc_playlists = integrations.soundcloud_playlists();
        let permalink = integrations
            .soundcloud_track(&state.track_id)
            .and_then(|t| t.soundcloud.as_ref())
            .and_then(|s| s.permalink_url.clone());
        if connected {
            menu = menu.separator();
            if ids.len() <= 1 {
                menu = menu.item(item(
                    list,
                    Icon::RadioTower,
                    "Play Related Tracks",
                    RowAction::SoundCloudRelated(state.track_id.clone()),
                ));
            }
            let (sc_list, sc_ids) = (list.clone(), ids.clone());
            menu = menu.item(
                MenuItem::new(Icon::ListPlus, "Add to SoundCloud Playlist").submenu(move |_| {
                    MenuSpec::new(220.0)
                        .items(sc_playlists.iter().map(|col| {
                            item(
                                &sc_list,
                                Icon::ListMusic,
                                &col.title,
                                RowAction::AddToSoundCloudPlaylist(sc_ids.clone(), col.id.clone()),
                            )
                        }))
                        .item(item(
                            &sc_list,
                            Icon::Plus,
                            "Create SoundCloud Playlist",
                            RowAction::CreateSoundCloudPlaylist(sc_ids.clone()),
                        ))
                }),
            );
            if let Some(cid) = &state.in_soundcloud_playlist {
                menu = menu.item(item(
                    list,
                    Icon::X,
                    "Remove from SoundCloud Playlist",
                    RowAction::RemoveFromSoundCloudPlaylist(ids.clone(), cid.clone()),
                ));
            }
        }
        if ids.len() <= 1 {
            if let Some(url) = permalink {
                menu = menu.item(item(
                    list,
                    Icon::Globe,
                    "Open on SoundCloud",
                    RowAction::OpenExternal(url),
                ));
            }
        }
    }
    if ids.len() <= 1 && state.file_actions {
        let id = state.track_id.clone();
        menu = menu.separator();
        if state.library_mode {
            menu = menu
                .item(item(
                    list,
                    Icon::User,
                    "View Artist",
                    RowAction::ViewArtist(id.clone()),
                ))
                .item(item(
                    list,
                    Icon::SquareLibrary,
                    "View Album",
                    RowAction::ViewAlbum(id.clone()),
                ))
                .separator();
        }
        menu = menu
            .item(item(
                list,
                Icon::FolderSearch,
                file_manager_label(),
                RowAction::ShowInFolder(id.clone()),
            ))
            .item(item(
                list,
                Icon::AudioWaveform,
                "Spectrogram",
                RowAction::Spectrogram(id.clone()),
            ))
            .item(item(
                list,
                Icon::Info,
                "Metadata",
                RowAction::Metadata(vec![id]),
            ));
    } else if ids.len() > 1 && state.file_actions {
        let label = format!("Edit Metadata ({} tracks)", ids.len());
        menu = menu
            .separator()
            .item(item(list, Icon::Info, &label, RowAction::Metadata(ids)));
    }
    menu
}

pub fn external_file_spec(path: String) -> MenuSpec {
    MenuSpec::new(208.0).item(
        MenuItem::new(Icon::FolderSearch, file_manager_label().to_string()).on_select(
            move |_, cx| {
                cx.reveal_path(std::path::Path::new(&path));
            },
        ),
    )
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

impl TrackList {
    /// The menu's library side, shared by every row this render.
    pub(super) fn menu_base(&self, cx: &gpui_kit::Context<Self>) -> RowMenuState {
        let shell = self.library.read(cx).shell();
        let selected = shell.selected_source.as_ref();
        let in_kind = |kind: SourceType| {
            selected
                .filter(|source| source.kind == kind)
                .and_then(|source| source.id.clone())
        };
        let in_soundcloud_playlist = selected
            .filter(|source| source.kind == SourceType::Soundcloud)
            .and_then(|source| source.id.clone())
            .filter(|id| id.starts_with("playlist:"));
        RowMenuState {
            track_id: String::new(),
            in_playlist: in_kind(SourceType::Playlist),
            in_soundcloud_playlist,
            in_tag: in_kind(SourceType::Tag),
            file_actions: true,
            is_soundcloud: false,
            library_mode: shell.settings.library.mode == LibraryMode::Library,
            in_player: false,
        }
    }
}
