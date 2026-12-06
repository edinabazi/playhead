//! The application menu (`menu.ts`) and what closing the window does. Electron shows a menu bar
//! only on macOS and hides the window on close so playback keeps going; the Dock icon brings it
//! back. Electron's Reload, Developer Tools and zoom items have no meaning here and are left out.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::{actions, App, KeyBinding, Menu, MenuItem, SystemMenuType, Window};

use crate::primary_key;

actions!(
    playhead_menu,
    [
        About,
        CheckForUpdates,
        Hide,
        HideOthers,
        ShowAll,
        Quit,
        CloseWindow,
        Minimize,
        Zoom,
        ToggleMiniPlayer,
        BringAllToFront,
        ReportBug,
    ]
);

/// Runs `act` on the active window once the current update is over. Key presses and menu actions
/// are dispatched inside the window's own update, where GPUI has taken the window out of its slot,
/// so updating it again right away fails ("window not found") and the action would do nothing.
fn with_window(cx: &mut App, act: impl FnOnce(&mut Window) + 'static) {
    cx.defer(move |cx| {
        if let Some(handle) = cx.active_window().or_else(|| cx.windows().first().copied()) {
            let _ = handle.update(cx, |_, window, _| act(window));
        }
    });
}

/// Settings › General's "Keep playing when the window closes", copied here for the window's
/// close handler, which runs outside the app's view.
static KEEP_PLAYING_ON_CLOSE: AtomicBool = AtomicBool::new(true);

pub fn set_keep_playing_on_close(keep: bool) {
    KEEP_PLAYING_ON_CLOSE.store(keep, Ordering::Relaxed);
}

/// Hides the app instead of closing the window, so playback keeps going: on macOS the Dock icon
/// brings it back, on Windows the tray does. GPUI cannot hide a window on Linux, so there the
/// window closes and the app quits, as it does everywhere when Settings › General says not to
/// keep playing.
///
/// The window's close handler passes the window it was called for, since GPUI is updating that
/// window when it asks; the Close Window action passes `None` and the active window is used.
pub fn close_window(window: Option<&mut Window>, cx: &mut App) {
    if !close_keeps_running() {
        cx.quit();
    } else if cfg!(target_os = "macos") {
        cx.hide();
    } else {
        hide_into_tray(window, cx);
    }
}

/// Whether closing the window keeps the app running (and the window, hidden).
pub fn close_keeps_running() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
        && KEEP_PLAYING_ON_CLOSE.load(Ordering::Relaxed)
}

#[cfg(target_os = "windows")]
fn hide_into_tray(window: Option<&mut Window>, cx: &mut App) {
    match window {
        Some(window) => super::win32::hide(window),
        None => with_window(cx, |window| super::win32::hide(window)),
    }
}

#[cfg(not(target_os = "windows"))]
fn hide_into_tray(_: Option<&mut Window>, _: &mut App) {}

pub fn install(cx: &mut App) {
    cx.on_action(|_: &About, cx| super::about::show(cx));
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &CloseWindow, cx| close_window(None, cx));
    cx.on_action(|_: &Minimize, cx| with_window(cx, |window| window.minimize_window()));
    cx.on_action(|_: &Zoom, cx| with_window(cx, |window| window.zoom_window()));
    cx.on_action(|_: &BringAllToFront, cx| cx.activate(true));
    cx.on_action(|_: &ReportBug, cx| super::bug_report::open(cx));
    cx.bind_keys([
        KeyBinding::new(primary_key!("q"), Quit, None),
        KeyBinding::new(primary_key!("w"), CloseWindow, None),
        KeyBinding::new(primary_key!("m"), Minimize, None),
        KeyBinding::new(primary_key!("shift-m"), ToggleMiniPlayer, None),
    ]);
    if !cfg!(target_os = "macos") {
        // Hiding the app or the other apps is a macOS idea: GPUI ignores it on Linux and panics
        // (`unimplemented!`) on Windows, where Ctrl+Alt+H is also what AltGr+H sends.
        return;
    }
    cx.bind_keys([
        KeyBinding::new(primary_key!("h"), Hide, None),
        KeyBinding::new(primary_key!("alt-h"), HideOthers, None),
    ]);
    cx.set_menus([
        Menu::new("Playhead").items([
            MenuItem::action("About Playhead", About),
            MenuItem::separator(),
            MenuItem::action("Check for Updates...", CheckForUpdates),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide Playhead", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit Playhead", Quit),
        ]),
        Menu::new("File").items([MenuItem::action("Close Window", CloseWindow)]),
        Menu::new("Edit").items([
            MenuItem::action("Undo", Undo),
            MenuItem::action("Redo", Redo),
            MenuItem::separator(),
            MenuItem::action("Cut", Cut),
            MenuItem::action("Copy", Copy),
            MenuItem::action("Paste", Paste),
            MenuItem::action("Select All", SelectAll),
        ]),
        // macOS adds Enter Full Screen to a menu named View by itself.
        Menu::new("View"),
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", Zoom),
            MenuItem::action("Mini Player", ToggleMiniPlayer),
            MenuItem::separator(),
            MenuItem::action("Bring All to Front", BringAllToFront),
        ]),
        Menu::new("Help").items([MenuItem::action("Report a Bug…", ReportBug)]),
    ]);
}
