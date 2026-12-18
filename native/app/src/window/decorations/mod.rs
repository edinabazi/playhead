//! The window's own chrome where the app draws it.
//!
//! - Windows: the system title bar is hidden (as on macOS) so the app and its Mica backdrop reach
//!   the top edge; Windows still draws the frame, rounded corners, shadow and resize edges. The
//!   caption buttons are drawn here in Windows 11's metrics and glyphs, and are native caption
//!   areas (HTMINBUTTON, HTMAXBUTTON, HTCLOSE), so Snap Layouts, hover and close (`WM_CLOSE`, the
//!   same path as Alt+F4) are Windows' own.
//! - Linux: where the desktop decorates the window (X11, KDE and wlroots on Wayland) nothing is
//!   drawn. GNOME on Wayland draws no title bar, so GPUI reports `Decorations::Client`; there this
//!   adds a resize border and a minimise, maximise and close cluster in GNOME's round style in
//!   the empty strip at the top right.
//! - macOS keeps its traffic lights and draws nothing here.

use gpui_kit::{AnyElement, Window};

#[cfg(not(target_os = "windows"))]
mod client;
#[cfg(target_os = "windows")]
mod windows;

/// The height of the strip the Windows caption buttons fill, which the page keeps clear.
pub const CAPTION_HEIGHT: f32 = 32.0;

/// Wraps the app's root. `captions` is false in the mini player, which hides its window buttons
/// as macOS hides the traffic lights.
pub fn client_decorations(content: AnyElement, captions: bool, window: &mut Window) -> AnyElement {
    #[cfg(target_os = "windows")]
    return windows::client_decorations(content, captions, window);
    #[cfg(not(target_os = "windows"))]
    client::client_decorations(content, captions, window)
}
