//! The bodies of the sidebar groups: Library (or Folders), Playlists and Tags.

use std::collections::HashMap;

use gpui_kit::{
    prelude::*, AnyElement, App, ClickEvent, Context, Entity, IntoElement, ParentElement, Window,
};
use playhead_model::actions::{add_to_collection, CollectionKind};
use playhead_model::records::{SelectedSource, SourceType};
use playhead_model::settings::{LibraryMode, SidebarGroupId};

use super::folders::folder_items;
use super::group::{GroupAction, SidebarGroup};
use super::item::{sidebar_empty, DropHandler, SidebarItem};
use super::menus;
use super::view::{Sidebar, SidebarEvent};
use crate::stores::{HealthStore, IntegrationsStore, LibraryStore};
use crate::widgets::disclosure::Disclosure;
use crate::widgets::pill::PillProbe;
use crate::widgets::Icon;

pub struct GroupContext {
    pub sidebar: Entity<Sidebar>,
    pub library: Entity<LibraryStore>,
    pub integrations: Entity<IntegrationsStore>,
    pub health: Entity<HealthStore>,
    /// The group whose header is being dragged.
    pub dragged: Option<SidebarGroupId>,
    pub disclosures: HashMap<SidebarGroupId, Disclosure>,
    /// Where the selected row measures itself for the travelling pill.
    pub pill: PillProbe,
}

pub type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

impl GroupContext {
    pub fn select(&self, source: SelectedSource) -> ClickHandler {
        let library = self.library.clone();
        Box::new(move |_, _, cx| {
            library.update(cx, |library, cx| library.select(source.clone(), cx))
        })
    }

    pub fn emit(&self, event: SidebarEvent) -> ClickHandler {
        let sidebar = self.sidebar.clone();
        Box::new(move |_, _, cx| sidebar.update(cx, |_, cx| cx.emit(event.clone())))
    }

    /// Adds dropped tracks to a playlist or tag, as the row menu's "Add to" does.
    fn add_dropped(&self, kind: CollectionKind, id: &str) -> DropHandler {
        let library = self.library.clone();
        let id = id.to_string();
        Box::new(move |dragged, _, cx| {
            let (id, ids) = (id.clone(), dragged.ids.clone());
            library.update(cx, |library, cx| {
                library.update(cx, move |shell| add_to_collection(shell, kind, &id, &ids))
            });
        })
    }

    fn group(&self, id: SidebarGroupId, group: SidebarGroup) -> SidebarGroup {
        group
            .reorderable(id, self.sidebar.clone(), self.dragged == Some(id))
            .disclosure(self.disclosures.get(&id).cloned().unwrap_or_default())
    }

    fn toggle(&self, group: SidebarGroupId) -> ClickHandler {
        let sidebar = self.sidebar.clone();
        Box::new(move |_, _, cx| sidebar.update(cx, |sidebar, cx| sidebar.toggle_group(group, cx)))
    }
}

pub fn render(
    id: SidebarGroupId,
    collapsed: bool,
    context: &GroupContext,
    cx: &mut Context<Sidebar>,
) -> AnyElement {
    match id {
        SidebarGroupId::Library => library_group(collapsed, context, cx),
        SidebarGroupId::Playlists => playlists_group(collapsed, context, cx),
        SidebarGroupId::Tags => tags_group(collapsed, context, cx),
        SidebarGroupId::Soundcloud => soundcloud_group(collapsed, context, cx),
    }
}

fn is_source(selected: Option<&SelectedSource>, kind: SourceType, id: Option<&str>) -> bool {
    selected.is_some_and(|source| {
        source.kind == kind && id.is_none_or(|id| source.id.as_deref() == Some(id))
    })
}

fn library_group(collapsed: bool, context: &GroupContext, cx: &mut Context<Sidebar>) -> AnyElement {
    let library = context.library.read(cx);
    let shell = library.shell();
    let add_folder = GroupAction::new(
        "Add folder",
        Icon::FolderPlus,
        context.emit(SidebarEvent::AddFolder),
    );
    let toggle = context.toggle(SidebarGroupId::Library);
    if shell.settings.library.mode == LibraryMode::Library {
        let summary = library.summary();
        let selected = shell.selected_source.as_ref();
        let entries = [
            (
                "library-artists",
                Icon::User,
                "Artists",
                summary.artist_count,
                SourceType::LibraryArtists,
            ),
            (
                "library-albums",
                Icon::SquareLibrary,
                "Albums",
                summary.album_count,
                SourceType::LibraryAlbums,
            ),
            (
                "library-tracks",
                Icon::Music,
                "Tracks",
                summary.track_count,
                SourceType::LibraryTracks,
            ),
        ];
        let items = entries.map(|(key, icon, label, count, kind)| {
            SidebarItem::new(key, icon, label)
                .detail(count.to_string())
                .pill(&context.pill)
                .active(is_source(selected, kind, None))
                .on_click(context.select(SelectedSource::new(kind, None)))
                .into_any_element()
        });
        let group = SidebarGroup::new("library", "Library", collapsed, toggle);
        return context
            .group(SidebarGroupId::Library, group)
            .action(add_folder)
            .children(items)
            .child(health_item(context, selected, cx))
            .into_any_element();
    }
    let group = SidebarGroup::new("library", "Folders", collapsed, toggle);
    let group = context
        .group(SidebarGroupId::Library, group)
        .action(add_folder);
    if shell.folders.is_empty() {
        let empty = if context.library.read(cx).scanning() {
            "Scanning..."
        } else {
            "No folders added"
        };
        return group.child(sidebar_empty(empty)).into_any_element();
    }
    let health = health_item(context, shell.selected_source.as_ref(), cx);
    group
        .children(folder_items(context, cx))
        .child(health)
        .into_any_element()
}

/// Library health, with how many things want a look once there are any.
fn health_item(context: &GroupContext, selected: Option<&SelectedSource>, cx: &App) -> AnyElement {
    let problems = context.health.read(cx).counts().problems().unwrap_or(0);
    SidebarItem::new("library-health", Icon::Activity, "Library health")
        .when(problems > 0, |item| item.detail(problems.to_string()))
        .pill(&context.pill)
        .active(is_source(selected, SourceType::LibraryHealth, None))
        .on_click(context.select(SelectedSource::new(SourceType::LibraryHealth, None)))
        .into_any_element()
}

fn playlists_group(
    collapsed: bool,
    context: &GroupContext,
    cx: &mut Context<Sidebar>,
) -> AnyElement {
    let library = context.library.read(cx);
    let shell = library.shell();
    let selected = shell.selected_source.as_ref();
    let loved_count = shell.favorite_track_ids.len();
    let recent_count = library.summary().recently_played_count;
    let group = SidebarGroup::new(
        "playlists",
        "Playlists",
        collapsed,
        context.toggle(SidebarGroupId::Playlists),
    );
    let mut group = context
        .group(SidebarGroupId::Playlists, group)
        .action(GroupAction::new(
            "New smart playlist",
            Icon::ListFilter,
            context.emit(SidebarEvent::CreateSmartPlaylist),
        ))
        .action(GroupAction::new(
            "Import playlist",
            Icon::Upload,
            context.emit(SidebarEvent::ImportPlaylist),
        ))
        .action(GroupAction::new(
            "Create playlist",
            Icon::Plus,
            context.emit(SidebarEvent::CreatePlaylist),
        ));
    if loved_count == 0
        && recent_count == 0
        && shell.playlists.is_empty()
        && shell.smart_playlists.is_empty()
    {
        return group
            .child(sidebar_empty("No playlists yet"))
            .into_any_element();
    }
    if loved_count > 0 {
        group = group.child(
            SidebarItem::new("loved", Icon::HeartFilled, "Loved")
                .detail(loved_count.to_string())
                .pill(&context.pill)
                .active(is_source(selected, SourceType::Loved, None))
                .on_click(context.select(SelectedSource::new(SourceType::Loved, None))),
        );
    }
    if recent_count > 0 {
        group = group.child(
            SidebarItem::new("recently-played", Icon::Clock, "Recently Played")
                .detail(recent_count.to_string())
                .pill(&context.pill)
                .active(is_source(selected, SourceType::RecentlyPlayed, None))
                .on_click(context.select(SelectedSource::new(SourceType::RecentlyPlayed, None))),
        );
    }
    for playlist in &shell.playlists {
        let item = SidebarItem::new(
            gpui_kit::SharedString::from(format!("playlist-{}", playlist.id)),
            Icon::ListMusic,
            playlist.name.clone(),
        )
        .detail(playlist.track_ids.len().to_string())
        .pill(&context.pill)
        .active(is_source(
            selected,
            SourceType::Playlist,
            Some(&playlist.id),
        ))
        .on_click(context.select(SelectedSource::new(
            SourceType::Playlist,
            Some(playlist.id.clone()),
        )))
        .on_drop_tracks(context.add_dropped(CollectionKind::Playlist, &playlist.id));
        group = group.child(menus::playlist_menu(item, &playlist.id, context));
    }
    for playlist in &shell.smart_playlists {
        let item = SidebarItem::new(
            gpui_kit::SharedString::from(format!("smart-{}", playlist.id)),
            Icon::ListFilter,
            playlist.name.clone(),
        )
        .pill(&context.pill)
        .active(is_source(
            selected,
            SourceType::SmartPlaylist,
            Some(&playlist.id),
        ))
        .on_click(context.select(SelectedSource::new(
            SourceType::SmartPlaylist,
            Some(playlist.id.clone()),
        )));
        group = group.child(menus::smart_playlist_menu(item, &playlist.id, context));
    }
    group.into_any_element()
}

fn tags_group(collapsed: bool, context: &GroupContext, cx: &mut Context<Sidebar>) -> AnyElement {
    let library = context.library.read(cx);
    let shell = library.shell();
    let selected = shell.selected_source.as_ref();
    let group = SidebarGroup::new(
        "tags",
        "Tags",
        collapsed,
        context.toggle(SidebarGroupId::Tags),
    );
    let mut group = context
        .group(SidebarGroupId::Tags, group)
        .action(GroupAction::new(
            "Create tag",
            Icon::Plus,
            context.emit(SidebarEvent::CreateTag),
        ));
    if shell.tags.is_empty() {
        return group.child(sidebar_empty("No tags yet")).into_any_element();
    }
    for tag in &shell.tags {
        let item = SidebarItem::new(
            gpui_kit::SharedString::from(format!("tag-{}", tag.id)),
            Icon::Tag,
            tag.name.clone(),
        )
        .detail(tag.track_ids.len().to_string())
        .pill(&context.pill)
        .active(is_source(selected, SourceType::Tag, Some(&tag.id)))
        .on_click(context.select(SelectedSource::new(SourceType::Tag, Some(tag.id.clone()))))
        .on_drop_tracks(context.add_dropped(CollectionKind::Tag, &tag.id));
        group = group.child(menus::tag_menu(item, &tag.id, context));
    }
    group.into_any_element()
}

fn soundcloud_group(
    collapsed: bool,
    context: &GroupContext,
    cx: &mut Context<Sidebar>,
) -> AnyElement {
    let selected = context.library.read(cx).shell().selected_source.clone();
    let integrations_entity = context.integrations.clone();
    let refresh: ClickHandler = Box::new(move |_, _, cx| {
        integrations_entity.update(cx, |store, cx| store.refresh_soundcloud_collections(cx));
    });
    let group = SidebarGroup::new(
        "soundcloud",
        "SoundCloud",
        collapsed,
        context.toggle(SidebarGroupId::Soundcloud),
    );
    let mut group = context
        .group(SidebarGroupId::Soundcloud, group)
        .action(GroupAction::new(
            "Refresh SoundCloud",
            Icon::RefreshCw,
            refresh,
        ));
    let integrations = context.integrations.read(cx);
    let collections = integrations.soundcloud_collections();
    if collections.is_empty() {
        let label = if integrations.soundcloud_collections_loading() {
            "Loading SoundCloud…"
        } else if integrations.soundcloud_collections_error().is_some() {
            "Couldn't load SoundCloud"
        } else {
            "No SoundCloud collections"
        };
        return group.child(sidebar_empty(label)).into_any_element();
    }
    for col in collections {
        let row_icon = match col.id.as_str() {
            "liked-tracks" => Icon::HeartFilled,
            "uploads" => Icon::Upload,
            "feed" => Icon::RadioTower,
            id if id.starts_with("playlist:") => Icon::ListMusic,
            _ => Icon::Music,
        };
        let mut item = SidebarItem::new(
            gpui_kit::SharedString::from(format!("sc-{}", col.id)),
            row_icon,
            col.title.clone(),
        )
        .pill(&context.pill)
        .active(is_source(
            selected.as_ref(),
            SourceType::Soundcloud,
            Some(&col.id),
        ))
        .on_click(context.select(SelectedSource::new(
            SourceType::Soundcloud,
            Some(col.id.clone()),
        )));
        if let Some(count) = col.track_count {
            item = item.detail(count.to_string());
        }
        group = group.child(item);
    }
    group.into_any_element()
}
