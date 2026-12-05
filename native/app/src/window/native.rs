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
    #[cfg(not(target_os = "macos"))]
    let _ = (window, floating);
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
