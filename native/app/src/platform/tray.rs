//! The tray icon on Windows, which does there what the menu bar icon does on macOS: clicking it
//! or "Show Playhead" brings the hidden window back, and its menu plays, pauses and skips, opens
//! the mini player and quits. GPUI has no tray, so this uses `tray-icon`, whose events arrive on
//! its own callbacks and are passed to the app on a channel.
//!
//! The icon goes up at start-up, before the library is open, so the window can always be brought
//! back; the playback items start disabled and come alive once `connect` hands over the stores.

use std::rc::Rc;

use futures::channel::mpsc::unbounded;
use futures::StreamExt;
use gpui_kit::{App, Entity, Global, Subscription};
use image::imageops::FilterType;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use super::menubar::MenuBarState;
use super::win32;
use crate::stores::PlaybackStore;

const TOGGLE_PLAY: &str = "toggle-play";
const NEXT: &str = "next";
const PREVIOUS: &str = "previous";
const SHOW: &str = "show";
const MINI_PLAYER: &str = "mini-player";
const QUIT: &str = "quit";
/// Windows draws tray icons at 16 px (32 px on 2x displays); the 1024 px icon is scaled once.
const ICON_SIZE: u32 = 32;
/// The margin macOS icons keep, in the 1024 px icon. Windows icons fill their square (#122).
const ICON_MARGIN: u32 = 95;

/// Switches the main window to the mini player and back.
type ToggleMini = Rc<dyn Fn(&mut App)>;

/// Kept for the life of the app: dropping the icon removes it.
struct Tray {
    icon: TrayIcon,
    play_pause: MenuItem,
    next: MenuItem,
    previous: MenuItem,
    playback: Option<Entity<PlaybackStore>>,
    toggle_mini: Option<ToggleMini>,
    last: Option<MenuBarState>,
    _observe: Option<Subscription>,
}

impl Global for Tray {}

#[derive(Clone, Copy)]
enum TrayAction {
    Reveal,
    TogglePlay,
    Next,
    Previous,
    MiniPlayer,
    Quit,
}

pub fn install(cx: &mut App) {
    let tray = match build() {
        Ok(tray) => tray,
        Err(error) => {
            log::warn!("no tray icon: {error}");
            return;
        }
    };
    let (sender, mut receiver) = unbounded();
    let clicks = sender.clone();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            let _ = clicks.unbounded_send(TrayAction::Reveal);
        }
    }));
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let action = match event.id.0.as_str() {
            TOGGLE_PLAY => TrayAction::TogglePlay,
            NEXT => TrayAction::Next,
            PREVIOUS => TrayAction::Previous,
            SHOW => TrayAction::Reveal,
            MINI_PLAYER => TrayAction::MiniPlayer,
            QUIT => TrayAction::Quit,
            _ => return,
        };
        let _ = sender.unbounded_send(action);
    }));
    cx.set_global(tray);
    cx.spawn(async move |cx| {
        while let Some(action) = receiver.next().await {
            cx.update(|cx| handle(action, cx));
        }
    })
    .detach();
}

/// Gives the tray the playback store and the mini player switch, once the library is open.
pub fn connect(playback: Entity<PlaybackStore>, toggle_mini: ToggleMini, cx: &mut App) {
    if !cx.has_global::<Tray>() {
        return;
    }
    let observe = cx.observe(&playback, |playback, cx| sync(&playback, cx));
    let tray = cx.global_mut::<Tray>();
    tray.playback = Some(playback.clone());
    tray.toggle_mini = Some(toggle_mini);
    tray._observe = Some(observe);
    sync(&playback, cx);
}

fn handle(action: TrayAction, cx: &mut App) {
    let (playback, toggle_mini) = match cx.try_global::<Tray>() {
        Some(tray) => (tray.playback.clone(), tray.toggle_mini.clone()),
        None => (None, None),
    };
    match action {
        TrayAction::Reveal => reveal(cx),
        TrayAction::TogglePlay => {
            if let Some(playback) = playback {
                playback.update(cx, |playback, cx| playback.toggle(cx));
            }
        }
        TrayAction::Next => {
            if let Some(playback) = playback {
                playback.update(cx, |playback, cx| playback.step(1, cx));
            }
        }
        TrayAction::Previous => {
            if let Some(playback) = playback {
                playback.update(cx, |playback, cx| playback.step(-1, cx));
            }
        }
        TrayAction::MiniPlayer => {
            // The mini player is the main window at another size. Hidden in the tray, it changes
            // before it shows, so the full window never appears first (#137). GPUI queues the
            // resize, so the reveal queues behind it.
            if hidden_in_tray(cx) {
                if let Some(toggle_mini) = toggle_mini {
                    toggle_mini(cx);
                }
                cx.spawn(async move |cx| cx.update(reveal)).detach();
            } else {
                reveal(cx);
                if let Some(toggle_mini) = toggle_mini {
                    toggle_mini(cx);
                }
            }
        }
        TrayAction::Quit => cx.quit(),
    }
}

/// Follows playback: Play or Pause, the skip items enabled only with a track, and the tooltip
/// naming what plays.
fn sync(playback: &Entity<PlaybackStore>, cx: &mut App) {
    let next = MenuBarState::of(playback.read(cx));
    let tray = cx.global_mut::<Tray>();
    if tray.last.as_ref() == Some(&next) {
        return;
    }
    tray.play_pause
        .set_text(if next.playing { "Pause" } else { "Play" });
    for item in [&tray.play_pause, &tray.next, &tray.previous] {
        item.set_enabled(next.has_track);
    }
    if let Err(error) = tray.icon.set_tooltip(Some(next.tooltip())) {
        log::warn!("could not update the tray tooltip: {error}");
    }
    tray.last = Some(next);
}

fn build() -> Result<Tray, String> {
    let play_pause = MenuItem::with_id(TOGGLE_PLAY, "Play", false, None);
    let next = MenuItem::with_id(NEXT, "Next Track", false, None);
    let previous = MenuItem::with_id(PREVIOUS, "Previous Track", false, None);
    let menu = Menu::with_items(&[
        &play_pause,
        &next,
        &previous,
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id(SHOW, "Show Playhead", true, None),
        &MenuItem::with_id(MINI_PLAYER, "Mini Player", true, None),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id(QUIT, "Quit Playhead", true, None),
    ])
    .map_err(|error| error.to_string())?;
    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_icon(icon()?)
        .with_tooltip("Playhead")
        .build()
        .map_err(|error| error.to_string())?;
    Ok(Tray {
        icon,
        play_pause,
        next,
        previous,
        playback: None,
        toggle_mini: None,
        last: None,
        _observe: None,
    })
}

fn icon() -> Result<Icon, String> {
    let png = include_bytes!("../../../../resources/playhead-icon.png");
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    let side = image.width() - ICON_MARGIN * 2;
    let image = image
        .crop_imm(ICON_MARGIN, ICON_MARGIN, side, side)
        .resize(ICON_SIZE, ICON_SIZE, FilterType::Lanczos3)
        .into_rgba8();
    let (width, height) = image.dimensions();
    Icon::from_rgba(image.into_raw(), width, height).map_err(|error| error.to_string())
}

/// Whether closing the window hid it here.
fn hidden_in_tray(cx: &mut App) -> bool {
    cx.windows().first().is_some_and(|window| {
        window
            .update(cx, |_, window, _| win32::is_hidden(window))
            .unwrap_or(false)
    })
}

/// Brings the main window back from the tray.
fn reveal(cx: &mut App) {
    cx.activate(true);
    if let Some(window) = cx.windows().first() {
        let _ = window.update(cx, |_, window, _| win32::reveal(window));
    }
}
