//! The root view: the sidebar column straight on the window's frame, and the page card beside it
//! (ground, a hairline, 8 px in from the window's edges) holding the player and the list, and the
//! Sound card docked on the right while it is open (`app/sound_card.rs` sizes the window for it).

mod dialogs;
mod editors;
mod events;
mod library_ops;
mod playlists;
mod search;
mod settings;
mod shortcuts;
mod sound_card;

pub use shortcuts::bind as bind_keys;

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, size, AnyElement, App, Context, ElementId, Entity, ExternalPaths,
    FocusHandle, IntoElement, MouseButton, MouseMoveEvent, ParentElement, Pixels, Render,
    SharedString, Size, Styled, Subscription, Task, Window,
};
use playhead_model::paths::DataPaths;
use playhead_model::runtime::RuntimeState;
use playhead_model::window_state::WindowState;

use crate::features::library::{detail_header, LibraryBrowser};
use crate::features::lyrics::LyricsPanel;
use crate::features::player::{Player, SoundDock};
use crate::features::queue::QueuePanel;
use crate::features::sidebar::Sidebar;
use crate::features::toasts::Toasts;
use crate::features::tracks::TrackList;
use crate::platform::discord::DiscordPresence;
use crate::platform::menu::{CheckForUpdates, ToggleMiniPlayer};
use crate::platform::menubar::MenuBarController;
use crate::platform::now_playing::NowPlaying;
use crate::stores::{
    AnalysisQueue, FolderWatcher, IntegrationsStore, LibraryStore, LyricsStore, PlaybackStore,
    ScanStore, ToastStore, TrackListStore,
};
use crate::theme::{self, TypeStyled};
use crate::window as frame;

/// The open library and the views over it. `None` when the database could not be opened.
struct Views {
    library: Entity<LibraryStore>,
    integrations: Entity<IntegrationsStore>,
    sidebar: Entity<Sidebar>,
    tracks: Entity<TrackList>,
    browser: Entity<LibraryBrowser>,
    playback: Entity<PlaybackStore>,
    player: Entity<Player>,
    sound_dock: Entity<SoundDock>,
    toasts: Entity<ToastStore>,
    toast_view: Entity<Toasts>,
    scan: Entity<ScanStore>,
    analysis: Entity<AnalysisQueue>,
    lyrics: Entity<LyricsStore>,
    lyrics_panel: Entity<LyricsPanel>,
    _watcher: Entity<FolderWatcher>,
    _now_playing: Option<Entity<NowPlaying>>,
    _menubar: Option<Entity<MenuBarController>>,
    _discord: Entity<DiscordPresence>,
}

pub struct PlayheadApp {
    paths: DataPaths,
    focus: FocusHandle,
    views: Result<Views, SharedString>,
    /// Open dialogs, drawn over everything; the last one is on top.
    dialogs: Vec<dialogs::OpenDialog>,
    /// The open menu, over the dialogs.
    menus: Option<Entity<crate::widgets::menu::MenuHost>>,
    /// The Appearance pane's transparency while its slider moves.
    transparency_preview: Option<f64>,
    /// Current sidebar column width (`SIDEBAR_COLUMN..=SIDEBAR_MAX_COLUMN`), persisted in
    /// `native-runtime.json`.
    sidebar_width: f32,
    /// `(start_mouse_x, start_sidebar_width)` while the sidebar's right edge is dragged.
    sidebar_drag: Option<(f32, f32)>,
    save_frame: Option<Task<()>>,
    /// Latest window bounds observed, flushed synchronously on quit.
    latest_frame: Rc<Cell<Option<WindowState>>>,
    /// Compact Mini-Player mode (hides sidebar & track list, shrinks window to a floating bar).
    mini_player: bool,
    mini_anim_gen: u64,
    full_size_before_mini: Option<Size<Pixels>>,
    /// `(width before, width set)` when opening the Sound card widened the window, to give the
    /// width back on close if it was not resized meanwhile.
    widened_for_sound: Option<(f32, f32)>,
    /// `(width without the card, until)` while the window resizes for the Sound card.
    sound_resize: Option<(f32, std::time::Instant)>,
    _subscriptions: Vec<Subscription>,
}

impl PlayheadApp {
    pub fn new(paths: DataPaths, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let latest_frame = Rc::new(Cell::new(Some(frame::frame_of(window.window_bounds()))));
        let sidebar_width = RuntimeState::load(&paths.native_runtime())
            .sidebar_width
            .map(|w| w as f32)
            .unwrap_or(theme::SIDEBAR_COLUMN)
            .clamp(theme::SIDEBAR_COLUMN, theme::SIDEBAR_MAX_COLUMN);
        cx.observe_window_bounds(window, |this, window, cx| {
            if this.mini_player {
                return;
            }
            let state = frame::frame_of(window.window_bounds());
            this.latest_frame.set(Some(state));
            this.save_frame = Some(frame::save_later(this.paths.window_state(), state, cx));
        })
        .detach();
        let mut subscriptions = Vec::new();
        let views = match LibraryStore::open(paths.clone()) {
            Ok(store) => {
                let library = cx.new(|_| store);
                let integrations = cx.new(|cx| IntegrationsStore::new(library.clone(), cx));
                let track_store =
                    cx.new(|cx| TrackListStore::new(library.clone(), integrations.clone(), cx));
                let analysis =
                    cx.new(|cx| AnalysisQueue::new(library.clone(), track_store.clone(), cx));
                let tracks = cx.new(|cx| TrackList::new(track_store, cx));
                let browser = cx.new(|cx| LibraryBrowser::new(library.clone(), cx));
                let playback =
                    cx.new(|cx| PlaybackStore::new(library.clone(), integrations.clone(), cx));
                integrations.update(cx, |int, cx| int.attach_playback(playback.clone(), cx));
                let queue = cx.new(|cx| QueuePanel::new(library.clone(), playback.clone(), cx));
                let sidebar =
                    cx.new(|cx| Sidebar::new(library.clone(), integrations.clone(), queue, cx));
                let lyrics = cx.new(|cx| LyricsStore::new(library.clone(), playback.clone(), cx));
                let lyrics_panel =
                    cx.new(|cx| LyricsPanel::new(lyrics.clone(), playback.clone(), cx));
                subscriptions.push(cx.observe(&lyrics, |_, _, cx| cx.notify()));
                let sound_dock = cx.new(|cx| SoundDock::new(library.clone(), playback.clone(), cx));
                let player = cx.new(|cx| {
                    Player::new(
                        library.clone(),
                        playback.clone(),
                        lyrics.clone(),
                        tracks.clone(),
                        sound_dock.clone(),
                        cx,
                    )
                });
                subscriptions.push(cx.subscribe(&playback, Self::on_playback));
                subscriptions.push(cx.observe(&playback, |this, playback, cx| {
                    let Ok(views) = &this.views else { return };
                    let (active, playing, track) = {
                        let pb = playback.read(cx);
                        let status = pb.status();
                        (
                            status.track_id.clone(),
                            status.playing,
                            pb.track().cloned(),
                        )
                    };
                    let target = track.and_then(|track| {
                        let shell = views.library.read(cx).shell();
                        let rate = shell.settings.playback.playback_rate;
                        let effective_bpm = track.bpm.filter(|&b| b > 0.0).map(|b| b * rate);
                        let key = shell.track_keys.get(&track.id).map(String::as_str);
                        playhead_model::harmonic::HarmonicTarget::new(
                            track.id,
                            effective_bpm,
                            key,
                        )
                    });
                    views.tracks.update(cx, |tracks, cx| {
                        tracks.set_playback(active, playing, cx);
                        tracks.set_harmonic_target(target, cx);
                    });
                }));
                let toasts = cx.new(|_| ToastStore::default());
                let toast_view = cx.new(|cx| Toasts::new(toasts.clone(), cx));
                subscriptions.push(cx.subscribe(&library, Self::on_library));
                subscriptions.push(cx.subscribe(&integrations, Self::on_integrations));
                subscriptions.push(cx.subscribe_in(&sidebar, window, Self::on_sidebar));
                subscriptions.push(cx.subscribe_in(&tracks, window, Self::on_tracks));
                subscriptions.push(cx.subscribe_in(&sound_dock, window, Self::on_sound_dock));
                // Reduce motion and the theme follow the saved settings; the theme also follows
                // the system's appearance while it is Auto.
                let look = |library: &Entity<LibraryStore>, cx: &mut App| {
                    let appearance = &library.read(cx).shell().settings.appearance;
                    let (reduced, preference) = (appearance.reduce_motion, appearance.theme);
                    crate::widgets::motion::set_reduced(reduced, cx);
                    theme::follow_theme(preference, cx);
                };
                look(&library, cx);
                subscriptions.push(cx.observe(&library, move |this, library, cx| {
                    look(&library, cx);
                    if let Ok(views) = &this.views {
                        let track = views.playback.read(cx).track().cloned();
                        let target = track.and_then(|track| {
                            let shell = library.read(cx).shell();
                            let rate = shell.settings.playback.playback_rate;
                            let effective_bpm = track.bpm.filter(|&b| b > 0.0).map(|b| b * rate);
                            let key = shell.track_keys.get(&track.id).map(String::as_str);
                            playhead_model::harmonic::HarmonicTarget::new(
                                track.id,
                                effective_bpm,
                                key,
                            )
                        });
                        views
                            .tracks
                            .update(cx, |tracks, cx| tracks.set_harmonic_target(target, cx));
                    }
                    cx.notify();
                }));
                let library_for_system = library.clone();
                subscriptions.push(cx.observe_window_appearance(window, move |_, _, cx| {
                    let preference = library_for_system
                        .read(cx)
                        .shell()
                        .settings
                        .appearance
                        .theme;
                    theme::follow_theme(preference, cx);
                }));
                let scan = cx.new(|_| ScanStore::new(library.clone()));
                subscriptions.push(cx.subscribe(&scan, Self::on_scan));
                let watcher = cx.new(|cx| FolderWatcher::new(library.clone(), scan.clone(), cx));
                // Quitting stops a running scan instead of waiting for it, and writes session
                // changes that are still waiting.
                let scan_on_quit = scan.clone();
                let library_on_quit = library.clone();
                let playback_on_quit = playback.clone();
                let analysis_on_quit = analysis.clone();
                let discord = DiscordPresence::start(library.clone(), playback.clone(), cx);
                let discord_on_quit = discord.clone();
                let frame_on_quit = latest_frame.clone();
                let frame_path_on_quit = paths.window_state();
                subscriptions.push(cx.on_app_quit(move |_, cx| {
                    if let Some(state) = frame_on_quit.get() {
                        let _ = state.write(&frame_path_on_quit);
                    }
                    discord_on_quit.read(cx).disconnect(cx);
                    scan_on_quit.read(cx).cancel();
                    playback_on_quit.update(cx, |playback, cx| {
                        playback.remember_position(cx);
                        playback.shutdown_network();
                    });
                    analysis_on_quit.update(cx, |analysis, cx| analysis.flush(cx));
                    library_on_quit.update(cx, |library, cx| library.flush(cx));
                    async {}
                }));
                let now_playing = NowPlaying::start(playback.clone(), window, cx);
                let app_for_menu = cx.entity().downgrade();
                let window_handle = window.window_handle();
                let on_toggle_mini: Rc<dyn Fn(&mut App)> = Rc::new(move |cx: &mut App| {
                    let _ = window_handle.update(cx, |_, window, cx| {
                        let _ = app_for_menu.update(cx, |this, cx| {
                            this.toggle_mini_player(window, cx);
                        });
                    });
                });
                let menubar =
                    MenuBarController::start(library.clone(), playback.clone(), on_toggle_mini, cx);
                Ok(Views {
                    library,
                    integrations,
                    sidebar,
                    tracks,
                    browser,
                    playback,
                    player,
                    sound_dock,
                    toasts,
                    toast_view,
                    scan,
                    analysis,
                    lyrics,
                    lyrics_panel,
                    _watcher: watcher,
                    _now_playing: now_playing,
                    _menubar: menubar,
                    _discord: discord,
                })
            }
            Err(error) => Err(format!("Could not open the library: {error}").into()),
        };
        let focus = cx.focus_handle();
        shortcuts::focus_root(window, &focus, cx);
        cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |this, cx| this.rescan_on_launch(cx));
        })
        .detach();
        Self {
            paths,
            focus,
            views,
            dialogs: Vec::new(),
            menus: crate::widgets::menu::host(cx),
            transparency_preview: None,
            sidebar_width,
            sidebar_drag: None,
            save_frame: None,
            latest_frame,
            mini_player: false,
            mini_anim_gen: 0,
            full_size_before_mini: None,
            widened_for_sound: None,
            sound_resize: None,
            _subscriptions: subscriptions,
        }
    }

    pub(super) fn toggle_mini_player(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let animate = !crate::widgets::motion::reduced(cx);
        self.mini_anim_gen = self.mini_anim_gen.wrapping_add(1);
        if self.mini_player {
            self.mini_player = false;
            if let Ok(views) = &self.views {
                views.player.update(cx, |p, cx| p.set_compact(false, cx));
            }
            if let Some(prev) = self.full_size_before_mini.take() {
                frame::resize_animated(window, prev, animate);
            }
        } else {
            self.full_size_before_mini = Some(window.viewport_size());
            self.mini_player = true;
            if let Ok(views) = &self.views {
                views.player.update(cx, |p, cx| p.set_compact(true, cx));
            }
            frame::resize_animated(window, size(px(480.0), px(274.0)), animate);
        }
        cx.notify();
    }

    fn save_sidebar_width(&self) {
        let width = f64::from(self.sidebar_width);
        let path = self.paths.native_runtime();
        if let Err(error) = RuntimeState::update(&path, |rt| rt.sidebar_width = Some(width)) {
            log::warn!("could not save sidebar width: {error}");
        }
    }

    fn finish_sidebar_drag(&mut self, cx: &mut Context<Self>) {
        if self.sidebar_drag.take().is_some() {
            self.save_sidebar_width();
            cx.notify();
        }
    }

    fn app_transparency(&self, cx: &Context<Self>) -> f64 {
        if let Some(preview) = self.transparency_preview {
            return preview;
        }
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

    /// Toasts and the open dialog, drawn over everything.
    fn overlays(&self) -> Vec<AnyElement> {
        let mut overlays = Vec::new();
        if let Ok(views) = &self.views {
            overlays.push(views.toast_view.clone().into_any_element());
        }
        overlays.extend(
            self.dialogs
                .iter()
                .map(|dialog| dialog.view.clone().into_any_element()),
        );
        overlays.extend(self.menus.clone().map(IntoElement::into_any_element));
        overlays
    }

    /// The Sound card's column on the right; empty, and no width, while it is closed. When the
    /// window cannot spare its width and still give the page `PAGE_MIN` (the window was made
    /// narrower after the card opened), it floats full height over the page's right edge.
    fn sound_dock(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (floating, following) = self.sound_dock_layout(window);
        let Ok(views) = &self.views else {
            return div().into_any_element();
        };
        views.sound_dock.update(cx, |dock, _| {
            dock.set_floating(floating);
            dock.set_following_window(following);
        });
        let dock = views.sound_dock.clone();
        if floating {
            div()
                .absolute()
                .top_0()
                .right_0()
                .bottom_0()
                .flex()
                .child(dock)
                .into_any_element()
        } else {
            dock.into_any_element()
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
                    _ if views.lyrics.read(cx).is_open() => {
                        views.lyrics_panel.clone().into_any_element()
                    }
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
                    .pt(px(theme::SPACE_7))
                    .px(px(theme::SPACE_8))
                    .child(views.player.clone())
                    // Space, not a box, between the player and the list. With the list's
                    // own top margin and its header's half-height, the header's words sit
                    // the player's row gap (`SPACE_6`) below it.
                    .when(
                        views.playback.read(cx).status().track_id.is_some(),
                        |column| column.child(div().flex_none().h(px(theme::SPACE_3))),
                    )
                    // Lists, lyrics and the browser are `no-drag` in Electron.
                    .child(
                        frame::no_drag(div())
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .child(list),
                    )
                    .into_any_element()
            }
            Err(message) => div()
                .p(px(theme::SPACE_8))
                .text_color(theme::muted())
                .child(message.clone())
                .into_any_element(),
        }
    }
}

impl Render for PlayheadApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sound_dock = self.sound_dock(window, cx);
        let transparency = self.app_transparency(cx);
        let sidebar_width = self.sidebar_width;
        let dragging_sidebar = self.sidebar_drag.is_some();
        let root = frame::drag_root(div().id("app-shell").track_focus(&self.focus));
        self.on_shortcuts(root, cx)
            .relative()
            .size_full()
            .flex()
            .font_family(theme::sans_family())
            .text_color(theme::ink())
            .text_style(theme::TextStyle::Body)
            .bg(theme::window_ground(transparency))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let Some((start_x, start_width)) = this.sidebar_drag else {
                    return;
                };
                if event.pressed_button != Some(MouseButton::Left) {
                    this.finish_sidebar_drag(cx);
                    return;
                }
                let next = (start_width + (f32::from(event.position.x) - start_x))
                    .round()
                    .clamp(theme::SIDEBAR_COLUMN, theme::SIDEBAR_MAX_COLUMN);
                if (next - this.sidebar_width).abs() >= 0.5 {
                    this.sidebar_width = next;
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.finish_sidebar_drag(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.finish_sidebar_drag(cx)),
            )
            .when(self.mini_player, |root| {
                let player = match &self.views {
                    Ok(views) => views.player.clone().into_any_element(),
                    Err(_) => div().into_any_element(),
                };
                let tracks = vec![
                    crate::widgets::motion::Track::movement(theme::curves::settle()),
                    crate::widgets::motion::Track::fade(theme::curves::quick()),
                ];
                let body = crate::widgets::motion::together(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .px(px(theme::SPACE_6))
                        .pb(px(theme::SPACE_6))
                        .child(player),
                    ElementId::NamedInteger("mini-player-in".into(), self.mini_anim_gen),
                    tracks,
                    cx,
                    |el, index, p| match index {
                        0 => el.top(px(8.0 * (1.0 - p))),
                        _ => el.opacity(p.clamp(0.0, 1.0)),
                    },
                );
                let top_inset = if cfg!(target_os = "macos") {
                    theme::TITLEBAR_INSET
                } else {
                    36.0
                };
                root.flex_col()
                    .child(
                        frame::drag_region(div())
                            .flex_none()
                            .h(px(top_inset))
                            .flex()
                            .items_start()
                            .justify_end()
                            .pt(px(if cfg!(target_os = "macos") {
                                (theme::TRAFFIC_LIGHT_Y - 7.0).max(8.0)
                            } else {
                                theme::SPACE_2
                            }))
                            .px(px(theme::SPACE_5))
                            .child(
                                frame::no_drag(div()).child(
                                    crate::widgets::IconButton::new(
                                        "exit-mini-player",
                                        crate::widgets::Icon::Minimize2,
                                    )
                                    .size(28.0)
                                    .icon_size(15.0)
                                    .tooltip("Exit Mini Player (⇧⌘M)")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_mini_player(window, cx)
                                    })),
                                ),
                            ),
                    )
                    .child(body)
            })
            .when(!self.mini_player, |root| {
                root
                    // The sidebar floats in its own card, inset from the window's edges; the page sits
                    // on the window itself.
                    .child(
                        frame::drag_region(div())
                            .flex()
                            .flex_col()
                            .flex_none()
                            .w(px(sidebar_width - theme::SIDEBAR_INSET))
                            .m(px(theme::SIDEBAR_INSET))
                            .mr_0()
                            .pt(px(if cfg!(target_os = "macos") {
                                theme::TITLEBAR_INSET - theme::SIDEBAR_INSET
                            } else {
                                theme::SPACE_3
                            }))
                            .px(px(theme::SPACE_4))
                            .rounded(px(theme::RADIUS_MD))
                            .border_1()
                            .border_color(theme::hairline())
                            // A tint over the page, so it stays one step off it at any transparency.
                            .bg(theme::hover_tint())
                            .child(self.sidebar_content()),
                    )
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .pt(px(theme::SIDEBAR_INSET))
                            .child(self.main_content(cx))
                            // The page's top inset moves the window, as a title bar would.
                            .child(
                                frame::drag_region(div())
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .right_0()
                                    .h(px(theme::SPACE_8)),
                            ),
                    )
                    .child(sound_dock)
                    // The strip above the sidebar card moves the window too.
                    .child(
                        frame::drag_region(div())
                            .absolute()
                            .top_0()
                            .left_0()
                            .w(px(sidebar_width))
                            .h(px(theme::SIDEBAR_INSET)),
                    )
                    // Draggable right edge of the sidebar card (`SIDEBAR_COLUMN..=SIDEBAR_MAX_COLUMN`).
                    .child(
                        frame::no_drag(div())
                            .id("sidebar-resize")
                            .group("sidebar-resize")
                            .absolute()
                            .top(px(theme::SIDEBAR_INSET))
                            .bottom(px(theme::SIDEBAR_INSET))
                            .left(px(sidebar_width - 4.0))
                            .w(px(8.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_col_resize()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &gpui_kit::MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    if event.click_count == 2 {
                                        this.sidebar_drag = None;
                                        this.sidebar_width = theme::SIDEBAR_COLUMN;
                                        this.save_sidebar_width();
                                        cx.notify();
                                        return;
                                    }
                                    this.sidebar_drag =
                                        Some((f32::from(event.position.x), this.sidebar_width));
                                    cx.notify();
                                }),
                            )
                            .child(
                                div()
                                    .w(px(2.0))
                                    .h(px(40.0))
                                    .rounded_full()
                                    .bg(if dragging_sidebar {
                                        theme::brand()
                                    } else {
                                        theme::alpha(theme::ink(), 0.0)
                                    })
                                    .when(!dragging_sidebar, |bar| {
                                        bar.group_hover("sidebar-resize", |style| {
                                            style.bg(theme::line_strong())
                                        })
                                    }),
                            ),
                    )
            })
            // Folders dropped anywhere on the window are added, as on Electron's sidebar and list.
            .border_2()
            .border_color(theme::alpha(theme::brand(), 0.0))
            .drag_over::<ExternalPaths>(|style, _, _, _| style.border_color(theme::brand()))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.add_folder_paths(paths.paths().to_vec(), cx)
            }))
            .on_action(cx.listener(|this, _: &CheckForUpdates, _, cx| {
                this.check_for_updates(cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleMiniPlayer, window, cx| {
                this.toggle_mini_player(window, cx)
            }))
            .children(self.overlays())
    }
}
