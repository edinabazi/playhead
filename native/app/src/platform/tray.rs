//! The tray icon on Windows (`createTray` in `src/main/index.ts`): clicking it or "Open Playhead"
//! brings the hidden window back, "Quit Playhead" quits. GPUI has no tray, so this uses
//! `tray-icon`, whose events arrive on its own callbacks and are passed to the app on a channel.

use futures::channel::mpsc::unbounded;
use futures::StreamExt;
use gpui_kit::{App, Global};
use image::imageops::FilterType;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use super::win32;

const OPEN: &str = "open";
const QUIT: &str = "quit";
/// Windows draws tray icons at 16 px (32 px on 2x displays); the 1024 px icon is scaled once.
const ICON_SIZE: u32 = 32;

/// Kept for the life of the app: dropping it removes the icon.
struct Tray(#[allow(dead_code)] TrayIcon);

impl Global for Tray {}

enum TrayAction {
    Reveal,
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
            OPEN => TrayAction::Reveal,
            QUIT => TrayAction::Quit,
            _ => return,
        };
        let _ = sender.unbounded_send(action);
    }));
    cx.set_global(Tray(tray));
    cx.spawn(async move |cx| {
        while let Some(action) = receiver.next().await {
            cx.update(|cx| match action {
                TrayAction::Reveal => reveal(cx),
                TrayAction::Quit => cx.quit(),
            });
        }
    })
    .detach();
}

fn build() -> Result<TrayIcon, String> {
    let menu = Menu::with_items(&[
        &MenuItem::with_id(OPEN, "Open Playhead", true, None),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id(QUIT, "Quit Playhead", true, None),
    ])
    .map_err(|error| error.to_string())?;
    TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_icon(icon()?)
        .with_tooltip("Playhead")
        .build()
        .map_err(|error| error.to_string())
}

fn icon() -> Result<Icon, String> {
    let png = include_bytes!("../../../../resources/playhead-icon.png");
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .map_err(|error| error.to_string())?
        .resize(ICON_SIZE, ICON_SIZE, FilterType::Lanczos3)
        .into_rgba8();
    let (width, height) = image.dimensions();
    Icon::from_rgba(image.into_raw(), width, height).map_err(|error| error.to_string())
}

/// Brings the main window back from the tray.
fn reveal(cx: &mut App) {
    cx.activate(true);
    if let Some(window) = cx.windows().first() {
        let _ = window.update(cx, |_, window, _| win32::reveal(window));
    }
}
