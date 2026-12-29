//! The root view: the sidebar column straight on the window's frame, and the page card beside it
//! (ground, a hairline, 8 px in from the window's edges) holding the player and the list, and the
//! Sound card docked on the right while it is open (`app/sound_card.rs` sizes the window for it).

mod dialogs;
mod editors;
mod events;
mod general;
mod health;
mod library_ops;
mod mini_player;
mod onboarding;
mod playlists;
mod search;
mod settings;
mod shortcuts;
mod sound_card;

pub use shortcuts::bind as bind_keys;

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    canvas, deferred, div, prelude::*, px, AnyElement, AnyView, App, ContentMask, Context, Entity,
    ExternalPaths, FocusHandle, IntoElement, MouseButton, MouseMoveEvent, ParentElement, Pixels,
    Render, SharedString, Size, StyleRefinement, Styled, Subscription, Task, Window,
};
use playhead_model::paths::DataPaths;
use playhead_model::runtime::RuntimeState;
use playhead_model::window_state::WindowState;

use crate::features::library::{DetailHeader, LibraryBrowser};
use crate::features::lyrics::LyricsPanel;
use crate::features::player::{Player, SoundDock};
use crate::features::pocket::{Layout as PocketLayout, PocketPlayer};
use crate::features::queue::QueuePanel;
use crate::features::sidebar::Sidebar;
use crate::features::toasts::Toasts;
use crate::features::tracks::TrackList;
use crate::platform::discord::DiscordPresence;
use crate::platform::menu::{CheckForUpdates, ShowChangelog, ToggleMiniPlayer};
use crate::platform::menubar::MenuBarController;
use crate::platform::now_playing::NowPlaying;
use crate::stores::{
    AnalysisQueue, CoverColorStore, DesktopColorsStore, FolderWatcher, HealthStore, IntegrationsStore, LibraryStore,
    LyricsStore, PlaybackStore, ScanStore, ToastStore, TrackListStore, UpdaterStore,
};
use crate::theme::{self, TypeStyled};
use crate::window as frame;

/// The page's top inset. On Windows the page starts below the 32 px caption buttons, which sit
/// over its top-right corner (the page's own content adds `SPACE_7` more).
const PAGE_TOP: f32 = if cfg!(target_os = "windows") {
    frame::CAPTION_HEIGHT - theme::SPACE_7 + theme::SPACE_2
} else {
    theme::SIDEBAR_INSET
};
/// How much of the page's top moves the window: a caption's height on Windows, where it is the
/// only way to move it.
const CAPTION_STRIP: f32 = if cfg!(target_os = "windows") {
    frame::CAPTION_HEIGHT
} else {
    theme::SPACE_8
};
/// The strip above the sidebar card; on Windows it reaches over the card's empty top padding.
const SIDEBAR_STRIP: f32 = if cfg!(target_os = "windows") {
    frame::CAPTION_HEIGHT
} else {
    theme::SIDEBAR_INSET
};

/// The open library and the views over it. `None` when the database could not be opened.
struct Views {
    library: Entity<LibraryStore>,
    integrations: Entity<IntegrationsStore>,
    updater: Entity<UpdaterStore>,
    sidebar: Entity<Sidebar>,
    tracks: Entity<TrackList>,
    browser: Entity<LibraryBrowser>,
    detail_header: Entity<DetailHeader>,
    playback: Entity<PlaybackStore>,
    player: Entity<Player>,
    /// The mini player's contents.
    pocket: Entity<PocketPlayer>,
    sound_dock: Entity<SoundDock>,
    toasts: Entity<ToastStore>,
    toast_view: Entity<Toasts>,
    scan: Entity<ScanStore>,
    analysis: Entity<AnalysisQueue>,
    health: Entity<HealthStore>,
    lyrics: Entity<LyricsStore>,
    lyrics_panel: Entity<LyricsPanel>,
    _desktop_colors: Entity<DesktopColorsStore>,
    _cover_color: Entity<CoverColorStore>,
    _watcher: Entity<FolderWatcher>,
    _now_playing: Option<Entity<NowPlaying>>,
    /// The menu bar icon, while Settings › General shows it.
    menubar: Option<Entity<MenuBarController>>,
    /// What the menu bar's mini player button does, kept to start the icon again.
    toggle_mini: Rc<dyn Fn(&mut App)>,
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
    /// Settings › General as last applied, so a change to another setting leaves it alone.
    applied_general: Option<playhead_model::settings::GeneralSettings>,
    /// First-run onboarding over the whole window, until it's finished or skipped.
    onboarding: Option<Entity<crate::features::onboarding::Onboarding>>,
    _subscriptions: Vec<Subscription>,
}

impl PlayheadApp {
    pub fn new(paths: DataPaths, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let latest_frame = Rc::new(Cell::new(Some(frame::frame_of(window.window_bounds()))));
        let runtime = RuntimeState::load(&paths.native_runtime());
        let sidebar_width = runtime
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
                let updater = cx.new(|cx| UpdaterStore::new(library.clone(), cx));
                let track_store =
                    cx.new(|cx| TrackListStore::new(library.clone(), integrations.clone(), cx));
                let analysis =
                    cx.new(|cx| AnalysisQueue::new(library.clone(), track_store.clone(), cx));
                let tracks = cx.new(|cx| TrackList::new(track_store, cx));
                let browser = cx.new(|cx| LibraryBrowser::new(library.clone(), cx));
                let detail_header = cx.new(|cx| DetailHeader::new(library.clone(), cx));
                let health = cx.new(|cx| HealthStore::new(library.clone(), analysis.clone(), cx));
                let playback =
                    cx.new(|cx| PlaybackStore::new(library.clone(), integrations.clone(), cx));
                integrations.update(cx, |int, cx| int.attach_playback(playback.clone(), cx));
                let queue = cx.new(|cx| QueuePanel::new(library.clone(), playback.clone(), cx));
                let sidebar = cx.new(|cx| {
                    Sidebar::new(
                        library.clone(),
                        integrations.clone(),
                        updater.clone(),
                        queue,
                        cx,
                    )
                });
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
                let pocket = cx.new(|cx| {
                    PocketPlayer::new(library.clone(), playback.clone(), PocketLayout::Mini, cx)
                });
                subscriptions.push(cx.subscribe(&playback, Self::on_playback));
                let mut last_track_sync: Option<(Option<String>, bool, Option<u64>)> = None;
                subscriptions.push(cx.observe(&playback, move |this, playback, cx| {
                    let Ok(views) = &this.views else { return };
                    let (active, playing, track_id_bpm) = {
                        let pb = playback.read(cx);
                        let status = pb.status();
                        let bpm_bits = pb.track().and_then(|t| t.bpm).map(f64::to_bits);
                        (status.track_id.clone(), status.playing, bpm_bits)
                    };
                    let key = (active.clone(), playing, track_id_bpm);
                    if last_track_sync.as_ref() == Some(&key) {
                        return;
                    }
                    last_track_sync = Some(key);
                    let target = playback.read(cx).track().and_then(|track| {
                        let shell = views.library.read(cx).shell();
                        let rate = shell.settings.playback.playback_rate;
                        let effective_bpm = track.bpm.filter(|&b| b > 0.0).map(|b| b * rate);
                        let key = shell.track_keys.get(&track.id).map(String::as_str);
                        playhead_model::harmonic::HarmonicTarget::new(
                            track.id.clone(),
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
                subscriptions.push(cx.subscribe(&updater, Self::on_updater));
                subscriptions.push(cx.subscribe_in(&sidebar, window, Self::on_sidebar));
                subscriptions.push(cx.subscribe_in(&tracks, window, Self::on_tracks));
                subscriptions.push(cx.subscribe_in(&sound_dock, window, Self::on_sound_dock));
                // Apply appearance preferences on startup and whenever settings change.
                let look = |library: &Entity<LibraryStore>, cx: &mut App| {
                    let appearance = &library.read(cx).shell().settings.appearance;
                    let (reduced, preference) = (appearance.reduce_motion, appearance.theme);
                    crate::widgets::tooltip::set_delay(appearance.tooltip_delay, cx);
                    crate::widgets::motion::set_reduced(reduced, cx);
                    theme::follow_theme(preference, cx);
                };
                // Read before the first look, so the window never opens in other colours.
                let desktop_colors = cx.new(|cx| DesktopColorsStore::new(library.clone(), cx));
                look(&library, cx);
                let library_for_desktop = library.clone();
                subscriptions.push(cx.observe(&desktop_colors, move |_, _, cx| {
                    look(&library_for_desktop, cx);
                    // Settings and setup name the desktop, whichever theme is on.
                    cx.refresh_windows();
                }));
                let cover_color =
                    cx.new(|cx| CoverColorStore::new(library.clone(), playback.clone(), cx));
                // The full player, Mini Player and menu bar player all draw a waveform.
                subscriptions.push(cx.observe(&cover_color, |_, _, cx| cx.refresh_windows()));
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
                #[cfg(target_os = "windows")]
                crate::platform::tray::connect(playback.clone(), on_toggle_mini.clone(), cx);
                let general = library.read(cx).shell().settings.general.clone();
                crate::platform::menu::set_keep_playing_on_close(general.keep_playing_on_close);
                let menubar = general.menu_bar_icon.then(|| {
                    MenuBarController::start(
                        library.clone(),
                        playback.clone(),
                        on_toggle_mini.clone(),
                        cx,
                    )
                });
                subscriptions.push(cx.observe_in(&library, window, Self::apply_general));
                Ok(Views {
                    library,
                    integrations,
                    updater,
                    sidebar,
                    tracks,
                    browser,
                    detail_header,
                    playback,
                    player,
                    pocket,
                    sound_dock,
                    toasts,
                    toast_view,
                    scan,
                    analysis,
                    health,
                    lyrics,
                    lyrics_panel,
                    _watcher: watcher,
                    _desktop_colors: desktop_colors,
                    _cover_color: cover_color,
                    _now_playing: now_playing,
                    menubar: menubar.flatten(),
                    toggle_mini: on_toggle_mini,
                    _discord: discord,
                })
            }
            Err(error) => Err(format!("Could not open the library: {error}").into()),
        };
        let focus = cx.focus_handle();
        shortcuts::focus_root(window, &focus, cx);
        let onboarding = views.as_ref().ok().and_then(|views| {
            let (view, subscription) = onboarding::open(&paths, views, window, cx)?;
            subscriptions.push(subscription);
            Some(view)
        });
        cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |this, cx| this.rescan_on_launch(cx));
        })
        .detach();
        if let Ok(views) = &views {
            crate::telemetry::track_launch(views.library.clone(), views.integrations.clone(), cx);
        }
        let mut app = Self {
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
            applied_general: None,
            onboarding,
            _subscriptions: subscriptions,
        };
        app.maybe_show_post_update_changelog(window, cx);
        if runtime.mini_player
            && app.views.is_ok()
            && app.onboarding.is_none()
            && app.dialogs.is_empty()
        {
            // GPUI must have installed the window's resize handler before shrinking it.
            cx.defer_in(window, |app, window, cx| {
                app.set_mini_player(true, false, window, cx);
                cx.notify();
            });
        }
        app
    }

    pub(crate) fn full_window_frame(&self) -> Rc<Cell<Option<WindowState>>> {
        self.latest_frame.clone()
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
        overlays.extend(self.onboarding.clone().map(IntoElement::into_any_element));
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

    fn sidebar_content(
        &self,
        native_host: Entity<frame::native_layers::NativeLayerHost>,
        cx: &Context<Self>,
    ) -> AnyElement {
        match &self.views {
            Ok(views) => {
                let queue_bars = views.sidebar.read(cx).queue_bars(cx);
                let fill_slot = StyleRefinement::default().flex_1().min_h_0().size_full();
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .size_full()
                    .child(AnyView::from(views.sidebar.clone()).cached(fill_slot))
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |_, _, window, cx| {
                                #[cfg(target_os = "macos")]
                                native_host.update(cx, |host, _| host.paint_sidebar_selection(window));
                                let Some(geom) = queue_bars.get() else {
                                    return;
                                };
                                let mask = geom.clip.intersect(&window.content_mask().bounds);
                                if mask.is_empty() {
                                    return;
                                }
                                let reduced = crate::widgets::motion::reduced(cx);
                                let used_native = !reduced
                                    && native_host.update(cx, |host, _| {
                                        host.sync_bars(
                                            frame::native_layers::BarsSlot::Queue,
                                            geom.slot,
                                            mask,
                                            theme::brand(),
                                            window,
                                        )
                                    });
                                if !used_native {
                                    let time =
                                        crate::widgets::now_playing::stand_in_time(window, cx);
                                    window.with_content_mask(
                                        Some(ContentMask { bounds: mask }),
                                        |window| {
                                            crate::widgets::now_playing::paint_large_bars(
                                                geom.slot, time, window,
                                            );
                                        },
                                    );
                                }
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .into_any_element()
            }
            Err(_) => div().into_any_element(),
        }
    }

    fn main_content(
        &self,
        native_host: Entity<frame::native_layers::NativeLayerHost>,
        cx: &Context<Self>,
    ) -> AnyElement {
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
                let fill_slot = StyleRefinement::default().flex_1().min_h_0().size_full();
                let list = match kind {
                    _ if views.lyrics.read(cx).is_open() => {
                        views.lyrics_panel.clone().into_any_element()
                    }
                    Some(SourceType::LibraryArtists | SourceType::LibraryAlbums) => {
                        AnyView::from(views.browser.clone())
                            .cached(fill_slot)
                            .into_any_element()
                    }
                    _ => {
                        let active_bars = views.tracks.read(cx).active_bars();
                        let bars_host = native_host;
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .child(views.detail_header.clone())
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .size_full()
                                    .child(AnyView::from(views.tracks.clone()).cached(fill_slot))
                                    .child(
                                        canvas(
                                            |_, _, _| {},
                                            move |_, _, window, cx| {
                                                let Some(geom) = active_bars.get() else {
                                                    return;
                                                };
                                                let mask = geom
                                                    .clip
                                                    .intersect(&window.content_mask().bounds);
                                                if mask.is_empty() {
                                                    return;
                                                }
                                                let reduced = crate::widgets::motion::reduced(cx);
                                                let used_native = !reduced
                                                    && bars_host.update(cx, |host, _| {
                                                        host.sync_bars(
                                                            frame::native_layers::BarsSlot::TrackList,
                                                            geom.slot,
                                                            mask,
                                                            theme::brand(),
                                                            window,
                                                        )
                                                    });
                                                if !used_native {
                                                    let time =
                                                        crate::widgets::now_playing::stand_in_time(
                                                            window, cx,
                                                        );
                                                    window.with_content_mask(
                                                        Some(ContentMask { bounds: mask }),
                                                        |window| {
                                                            crate::widgets::now_playing::paint_bars(
                                                                geom.slot, time, window,
                                                            );
                                                        },
                                                    );
                                                }
                                            },
                                        )
                                        .absolute()
                                        .inset_0(),
                                    ),
                            )
                            .into_any_element()
                    }
                };
                // A moving waveform must claim its layer and update the mask as dialogs move.
                let player_el = if !self.dialogs.is_empty()
                    && self.transparency_preview.is_none()
                    && !(frame::native_layers::SUPPORTED && views.playback.read(cx).is_playing())
                {
                    let h = views.player.read(cx).measured_height();
                    if h > 0.0 {
                        AnyView::from(views.player.clone())
                            .cached(StyleRefinement::default().flex_none().w_full().h(px(h)))
                            .into_any_element()
                    } else {
                        views.player.clone().into_any_element()
                    }
                } else {
                    views.player.clone().into_any_element()
                };
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .pt(px(theme::SPACE_7))
                    .px(px(theme::SPACE_8))
                    .child(player_el)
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
        let overlays_clear = self.onboarding.is_none()
            && !crate::widgets::menu::any_open(cx)
            // Column grips drag an empty view, so nothing obscures the cached sidebar pill.
            && (!cx.has_active_drag()
                || cx.active_drag_cursor_style() == Some(gpui_kit::CursorStyle::ResizeColumn))
            && self.views.as_ref().ok().is_none_or(|views| {
                views.toasts.read(cx).items().is_empty()
                    && !views.sound_dock.read(cx).is_floating_open()
            });
        let settings_open = overlays_clear
            && self.transparency_preview.is_none()
            && self.dialog_open::<crate::features::settings::SettingsDialog>();
        let mut mounted_scopes = 0u8;
        if settings_open {
            mounted_scopes |= frame::native_layers::HoverScope::Settings.bit();
        } else if !self.mini_player && self.onboarding.is_none() && self.dialogs.is_empty() {
            if let Ok(views) = &self.views {
                let shell = views.library.read(cx).shell();
                if !shell.settings.session.queue.panel_open {
                    mounted_scopes |= frame::native_layers::HoverScope::Sidebar.bit();
                }
                if !views.lyrics.read(cx).is_open() {
                    let kind = shell.selected_source.as_ref().map(|s| s.kind);
                    if matches!(
                        kind,
                        Some(
                            playhead_model::records::SourceType::LibraryArtists
                                | playhead_model::records::SourceType::LibraryAlbums
                        )
                    ) {
                        mounted_scopes |= frame::native_layers::HoverScope::Browser.bit();
                    } else {
                        mounted_scopes |= frame::native_layers::HoverScope::TrackList.bit();
                    }
                }
            }
        }
        let native_host = frame::native_layers::host(window, cx);
        native_host.update(cx, |host, _cx| {
            host.begin_frame(overlays_clear && self.dialogs.is_empty());
            #[cfg(target_os = "macos")]
            if let Some(views) = self.views.as_ref().ok().filter(|views| {
                !host.allowed()
                    && !self.mini_player
                    && self.onboarding.is_none()
                    && !_cx.has_active_drag()
                    && !views.sound_dock.read(_cx).is_floating_open()
            }) {
                host.allow_masked_selection();
                if views.playback.read(_cx).is_playing() {
                    host.allow_masked_playback();
                }
            }
            host.set_mounted_scopes(mounted_scopes);
            // Settings owns its own hoverable rows, pill and fade above the occluding backdrop.
            if settings_open {
                host.allow_settings_native();
            }
        });
        let end_host = native_host.clone();
        let tooltips = crate::widgets::tooltip_host::layer(window, cx);
        let transparency = self.app_transparency(cx);
        let sidebar_width = self.sidebar_width;
        let dragging_sidebar = self.sidebar_drag.is_some();
        let root = frame::drag_root(div().id("app-shell").track_focus(&self.focus));
        let shell = self
            .on_shortcuts(root, cx)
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
            .when(self.mini_player, |root| self.mini_layout(root.flex_col(), cx))
            // Onboarding covers the window with the window's own ground, so the page stays out.
            .when(!self.mini_player && self.onboarding.is_none(), |root| {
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
                            } else if cfg!(target_os = "windows") {
                                // Clear of the caption strip, which overlaps the card's top.
                                frame::CAPTION_HEIGHT - theme::SIDEBAR_INSET
                            } else {
                                theme::SPACE_3
                            }))
                            .px(px(theme::SPACE_4))
                            .rounded(px(theme::RADIUS_MD))
                            .border_1()
                            .border_color(theme::hairline())
                            // A tint over the page, so it stays one step off it at any transparency.
                            .bg(theme::hover_tint())
                            .child(self.sidebar_content(native_host.clone(), cx)),
                    )
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .pt(px(PAGE_TOP))
                            .child(self.main_content(native_host.clone(), cx))
                            // The page's top inset moves the window, as a title bar would.
                            .child(
                                frame::caption_strip(div())
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .right_0()
                                    .h(px(CAPTION_STRIP)),
                            ),
                    )
                    .child(sound_dock)
                    // The strip above the sidebar card moves the window too.
                    .child(
                        frame::caption_strip(div())
                            .absolute()
                            .top_0()
                            .left_0()
                            .w(px(sidebar_width))
                            .h(px(SIDEBAR_STRIP)),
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
            .on_action(cx.listener(|this, _: &ShowChangelog, window, cx| {
                this.open_changelog(window, cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleMiniPlayer, window, cx| {
                this.toggle_mini_player(window, cx)
            }))
            .children(self.overlays())
            .child(tooltips)
            .child(
                deferred(
                    canvas(
                        |_, _, _| {},
                        move |_, _, _window, cx| {
                            #[cfg(target_os = "macos")]
                            frame::native_layers::NativeLayerHost::finish_hover(
                                &end_host, _window, cx,
                            );
                            end_host.update(cx, |host, _| host.end_frame());
                        },
                    )
                    .absolute()
                    .size_0(),
                )
                .with_priority(10),
            );
        frame::client_decorations(shell.into_any_element(), !self.mini_player, window)
    }
}
