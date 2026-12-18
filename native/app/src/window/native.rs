//! The AppKit window behind a GPUI window, for what GPUI has no API for: turning resizing off
//! and on, and placing a borderless panel exactly. Reached through the window's own view, never
//! `keyWindow`, which may be another window (the menu bar panel) at the time.

#[cfg(target_os = "macos")]
use objc2::rc::Retained;
#[cfg(target_os = "macos")]
use objc2_app_kit::{NSView, NSWindow};

#[cfg(target_os = "macos")]
pub fn ns_window(window: &gpui_kit::Window) -> Option<Retained<NSWindow>> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    // SAFETY: GPUI hands out its live content view; it outlives this call on the main thread.
    let view: &NSView = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
    view.window()
}

/// Orders a window off screen on macOS without hiding the whole application, so closing the main
/// window keeps playback running and lets the menu bar panel open without bringing it back.
#[cfg(target_os = "macos")]
pub fn hide_window(window: &gpui_kit::Window) {
    if let Some(ns) = ns_window(window) {
        ns.orderOut(None);
    }
}

/// Brings a window to the front on macOS, restoring it if the app was hidden (`⌘H`), the window
/// was minimized to the Dock, or it was ordered off screen on close.
#[cfg(target_os = "macos")]
pub fn reveal_window(window: &gpui_kit::Window) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;

    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        if app.isHidden() {
            app.unhide(None);
        }
    }
    if let Some(ns) = ns_window(window) {
        if ns.isMiniaturized() {
            ns.deminiaturize(None);
        }
        ns.makeKeyAndOrderFront(None);
    }
}

/// Whether the user can resize the window by its edges (and zoom it with the green button).
pub fn set_resizable(window: &gpui_kit::Window, resizable: bool) {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSWindowStyleMask;
        if let Some(ns) = ns_window(window) {
            let mut mask = ns.styleMask();
            mask.set(NSWindowStyleMask::Resizable, resizable);
            ns.setStyleMask(mask);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, resizable);
}

/// Keeps the window above other apps' windows (the mini player, when Settings › General says).
/// Does nothing on Linux, which shows no switch for it (`can_float`).
pub fn set_floating(window: &gpui_kit::Window, floating: bool) {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSFloatingWindowLevel, NSNormalWindowLevel};
        if let Some(ns) = ns_window(window) {
            let level = if floating {
                NSFloatingWindowLevel
            } else {
                NSNormalWindowLevel
            };
            ns.setLevel(level);
        }
    }
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        };
        if let Some(hwnd) = crate::platform::win32::handle(window) {
            let after = if floating {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            // SAFETY: the handle belongs to a window GPUI keeps open while `window` lives.
            unsafe {
                let _ = SetWindowPos(
                    HWND(hwnd),
                    Some(after),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }
    // Neither X11 nor Wayland gives GPUI a way to keep a window on top, so Linux has no switch.
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = (window, floating);
}

/// Whether `set_floating` does anything here.
pub const fn can_float() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
}

/// Hides or shows the close, minimize and zoom buttons.
pub fn set_traffic_lights_hidden(window: &gpui_kit::Window, hidden: bool) {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSWindowButton;
        if let Some(ns) = ns_window(window) {
            for kind in [
                NSWindowButton::CloseButton,
                NSWindowButton::MiniaturizeButton,
                NSWindowButton::ZoomButton,
            ] {
                if let Some(button) = ns.standardWindowButton(kind) {
                    button.setHidden(hidden);
                }
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, hidden);
}
