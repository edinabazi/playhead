//! The root view: the sidebar and the main column side by side, and nothing else.

mod shortcuts;

pub use shortcuts::bind as bind_keys;

use gpui_kit::{
    div, linear_color_stop, linear_gradient, prelude::*, px, AnyElement, Context, Entity,
    FocusHandle, IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Task,
    Window,
};
use playhead_model::paths::DataPaths;

use crate::features::library::{detail_header, LibraryBrowser};
use crate::features::player::Player;
use crate::features::sidebar::{Sidebar, SidebarEvent};
use crate::features::tracks::{TrackList, TrackListEvent};
use crate::stores::{LibraryEvent, LibraryStore, PlaybackEvent, PlaybackStore, TrackListStore};
use crate::{theme, window as frame};

/// The open library and the views over it. `None` when the database could not be opened.
struct Views {
    library: Entity<LibraryStore>,
    sidebar: Entity<Sidebar>,
    tracks: Entity<TrackList>,
    browser: Entity<LibraryBrowser>,
    playback: Entity<PlaybackStore>,
    player: Entity<Player>,
}

pub struct PlayheadApp {
    paths: DataPaths,
    focus: FocusHandle,
    views: Result<Views, SharedString>,
    save_frame: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl PlayheadApp {
    pub fn new(paths: DataPaths, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_bounds(window, |this, window, cx| {
            let state = frame::frame_of(window.window_bounds());
            this.save_frame = Some(frame::save_later(this.paths.window_state(), state, cx));
        })
        .detach();
        let mut subscriptions = Vec::new();
        let views = match LibraryStore::open(paths.clone()) {
            Ok(store) => {
                let library = cx.new(|_| store);
                let track_store = cx.new(|cx| TrackListStore::new(library.clone(), cx));
                let sidebar = cx.new(|cx| Sidebar::new(library.clone(), cx));
                let tracks = cx.new(|cx| TrackList::new(track_store, cx));
                let browser = cx.new(|cx| LibraryBrowser::new(library.clone(), cx));
                let playback = cx.new(|cx| PlaybackStore::new(library.clone(), cx));
                let player = cx.new(|cx| Player::new(library.clone(), playback.clone(), cx));
                subscriptions.push(cx.subscribe(&playback, Self::on_playback));
                subscriptions.push(cx.observe(&playback, |this, playback, cx| {
                    let Ok(views) = &this.views else { return };
                    let status = playback.read(cx).status();
                    let (active, playing) = (status.track_id.clone(), status.playing);
                    views
                        .tracks
                        .update(cx, |tracks, cx| tracks.set_playback(active, playing, cx));
                }));
                subscriptions.push(cx.subscribe(&library, |_, _, event, _| {
                    if let LibraryEvent::Toast(toast) = event {
                        log::info!("toast: {toast:?}");
                    }
                }));
                subscriptions.push(cx.subscribe(&sidebar, Self::on_sidebar));
                subscriptions.push(cx.subscribe(&tracks, Self::on_tracks));
                subscriptions.push(cx.observe(&library, |_, _, cx| cx.notify()));
                Ok(Views {
                    library,
                    sidebar,
                    tracks,
                    browser,
                    playback,
                    player,
                })
            }
            Err(error) => Err(format!("Could not open the library: {error}").into()),
        };
        let focus = cx.focus_handle();
        shortcuts::focus_root(window, &focus, cx);
        Self {
            paths,
            focus,
            views,
            save_frame: None,
            _subscriptions: subscriptions,
        }
    }

    fn app_transparency(&self, cx: &Context<Self>) -> f64 {
        match &self.views {
            Ok(views) => {
                views
                    .library
                    .read(cx)
                    .shell()
                    .settings
                    .appearance
                    .app_transparency
            }
            Err(_) => 95.0,
        }
    }

    fn on_sidebar(&mut self, _: Entity<Sidebar>, event: &SidebarEvent, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        use playhead_model::actions::{create_collection, CollectionKind};
        match event {
            SidebarEvent::CreatePlaylist => views.library.update(cx, |library, cx| {
                library.update(cx, |shell| {
                    create_collection(shell, CollectionKind::Playlist, "", &[])
                })
            }),
            SidebarEvent::CreateTag => views.library.update(cx, |library, cx| {
                library.update(cx, |shell| {
                    create_collection(shell, CollectionKind::Tag, "", &[])
                })
            }),
            SidebarEvent::ToggleQueue => views
                .sidebar
                .update(cx, |sidebar, cx| sidebar.toggle_queue(cx)),
            // Dialogs, folder picking, import/export and the queue land in M4 and M5.
            other => log::info!("sidebar action not wired yet: {other:?}"),
        }
    }

    fn on_playback(
        &mut self,
        _: Entity<PlaybackStore>,
        event: &PlaybackEvent,
        cx: &mut Context<Self>,
    ) {
        let Ok(views) = &self.views else { return };
        match event {
            PlaybackEvent::TrackChanged(id) => views
                .tracks
                .update(cx, |tracks, cx| tracks.reveal(id, false, cx)),
            PlaybackEvent::SleepStopped => log::info!("toast: Sleep timer stopped playback."),
        }
    }

    fn on_tracks(&mut self, _: Entity<TrackList>, event: &TrackListEvent, cx: &mut Context<Self>) {
        let Ok(views) = &self.views else { return };
        match event {
            TrackListEvent::Play { id, list } => {
                let list = list.clone();
                views
                    .playback
                    .update(cx, |playback, cx| playback.play_from_list(id, list, cx))
            }
            TrackListEvent::PlayNext(ids) | TrackListEvent::PlayLater(ids) => {
                log::info!("queue {} tracks", ids.len())
            }
            TrackListEvent::Metadata(id) => log::info!("metadata {id}"),
        }
    }

    fn sidebar_content(&self) -> AnyElement {
        match &self.views {
            Ok(views) => views.sidebar.clone().into_any_element(),
            Err(_) => div().into_any_element(),
        }
    }

    fn main_content(&self, cx: &Context<Self>) -> AnyElement {
        use playhead_model::records::SourceType;
        match &self.views {
            Ok(views) => {
                let kind = views
                    .library
                    .read(cx)
                    .shell()
                    .selected_source
                    .as_ref()
                    .map(|source| source.kind);
                let list = match kind {
                    Some(SourceType::LibraryArtists | SourceType::LibraryAlbums) => {
                        views.browser.clone().into_any_element()
                    }
                    _ => div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .children(detail_header(&views.library, cx))
                        .child(views.tracks.clone())
                        .into_any_element(),
                };
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap(px(theme::MAIN_GAP))
                    .child(views.player.clone())
                    .child(div().flex().flex_col().flex_1().min_h_0().child(list))
                    .into_any_element()
            }
            Err(message) => div()
                .p(px(24.0))
                .text_color(theme::text_secondary())
                .child(message.clone())
                .into_any_element(),
        }
    }
}

impl Render for PlayheadApp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let alpha = theme::shell_alpha(self.app_transparency(cx));
        let root = div().id("app-shell").track_focus(&self.focus);
        self.on_shortcuts(root, cx)
            .size_full()
            .flex()
            .gap(px(theme::SHELL_GAP))
            .p(px(theme::SHELL_PADDING))
            .font_family(theme::sans_family())
            .text_color(theme::foreground())
            .text_size(px(theme::TEXT_BASE))
            .bg(linear_gradient(
                180.0,
                linear_color_stop(theme::shell_top(alpha), 0.0),
                linear_color_stop(theme::shell_bottom(alpha), 1.0),
            ))
            .child(
                frame::drag_region(div())
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(theme::SIDEBAR_WIDTH))
                    .h_full()
                    .overflow_hidden()
                    .rounded(px(theme::PANEL_RADIUS))
                    .bg(theme::sidebar_background())
                    .pt(px(theme::SIDEBAR_PADDING_TOP))
                    .px(px(theme::SIDEBAR_PADDING_X))
                    .pb(px(theme::SIDEBAR_PADDING_BOTTOM))
                    .child(self.sidebar_content()),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(px(theme::MAIN_GAP))
                    .child(self.main_content(cx))
                    .child(
                        frame::drag_region(div())
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .h(px(theme::TOP_DRAG_HEIGHT)),
                    ),
            )
    }
}
