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
        ShowChangelog,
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

/// Hides the main window instead of closing it, so playback keeps going: on macOS the window is
/// ordered off screen (without hiding the whole app, so the menu bar panel can open without
/// bringing the main window back), and on Windows it hides into the tray. GPUI cannot hide a
/// window on Linux, so there the window closes and the app quits, as it does everywhere when
/// Settings › General says not to keep playing.
///
/// The window's close handler passes the window it was called for, since GPUI is updating that
/// window when it asks; the Close Window action passes `None` and the active window is used.
pub fn close_window(window: Option<&mut Window>, cx: &mut App) {
    if !close_keeps_running() {
        cx.quit();
    } else if cfg!(target_os = "macos") {
        hide_macos_window(window, cx);
    } else {
        hide_into_tray(window, cx);
    }
}

fn main_window(cx: &App) -> Option<gpui_kit::AnyWindowHandle> {
    cx.windows()
        .into_iter()
        .find(|window| window.downcast::<crate::app::PlayheadApp>().is_some())
        .or_else(|| cx.windows().first().copied())
}

/// Brings the app and its main window to the front (including when hidden, minimized, or ordered
/// off screen after close).
pub fn reveal_main_window(cx: &mut App) {
    cx.activate(true);
    let Some(main) = main_window(cx) else {
        return;
    };
    let reveal = |window: &mut Window| {
        #[cfg(target_os = "windows")]
        super::win32::reveal(window);
        #[cfg(target_os = "macos")]
        {
            crate::window::native::reveal_window(window);
            window.activate_window();
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        window.activate_window();
    };
    let _ = main.update(cx, |_, window, _| reveal(window));
    // Re-assert after the current update finishes: handles both dispatch from inside the main
    // window's own update and closing a secondary popup (e.g. the menu bar panel) in the same
    // turn, which could otherwise resign focus once removed.
    cx.defer(move |cx| {
        cx.activate(true);
        let _ = main.update(cx, |_, window, _| reveal(window));
    });
}

#[cfg(target_os = "macos")]
fn hide_macos_window(window: Option<&mut Window>, cx: &mut App) {
    match window {
        Some(window) => crate::window::native::hide_window(window),
        None => {
            let main = main_window(cx);
            cx.defer(move |cx| {
                let Some(active) = cx.active_window() else {
                    return;
                };
                if Some(active) == main {
                    let _ = active.update(cx, |_, window, _| {
                        crate::window::native::hide_window(window);
                    });
                } else {
                    // Secondary windows (e.g. the menu bar panel) simply close on ⌘W.
                    let _ = active.update(cx, |_, window, _| window.remove_window());
                }
            });
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn hide_macos_window(_: Option<&mut Window>, _: &mut App) {}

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
    cx.on_action(|_: &BringAllToFront, cx| reveal_main_window(cx));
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
        Menu::new("Help").items([
            MenuItem::action("What's New…", ShowChangelog),
            MenuItem::action("Report a Bug…", ReportBug),
        ]),
    ]);
}
