//! The main window's Win32 handle, for what GPUI does not do on Windows: hiding one window (its
//! `hide` does nothing there) and giving the system media controls (SMTC) a window to belong to.

use std::ffi::c_void;

use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow, SW_HIDE, SW_RESTORE, SW_SHOW,
};

/// The window's `HWND`, as the raw pointer souvlaki takes.
pub fn handle(window: &Window) -> Option<*mut c_void> {
    // Fully qualified: GPUI's inherent `Window::window_handle` (an `AnyWindowHandle`) shadows
    // the raw-window-handle trait method.
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as *mut c_void),
        _ => None,
    }
}

/// Hides the window into the tray; playback keeps going (`keepPlaybackWindowAlive`).
pub fn hide(window: &Window) {
    if let Some(hwnd) = handle(window) {
        // SAFETY: the handle belongs to a window GPUI keeps open for as long as `window` lives.
        unsafe {
            let _ = ShowWindow(HWND(hwnd), SW_HIDE);
        }
    }
}

/// Whether `hide` put the window away. A minimised one does not count: it cannot take a new size
/// until it is restored.
pub fn is_hidden(window: &Window) -> bool {
    handle(window).is_some_and(|hwnd| {
        let hwnd = HWND(hwnd);
        // SAFETY: as in `hide`.
        unsafe { !IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() }
    })
}

/// Shows the window again, restoring it when minimised, and brings it to the front
/// (`revealOrCreateMainWindow`).
pub fn reveal(window: &mut Window) {
    if let Some(hwnd) = handle(window) {
        let hwnd = HWND(hwnd);
        // SAFETY: as in `hide`.
        unsafe {
            let show = if IsIconic(hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_SHOW
            };
            let _ = ShowWindow(hwnd, show);
            let _ = SetForegroundWindow(hwnd);
        }
    }
    window.activate_window();
}
