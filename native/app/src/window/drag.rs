//! Window dragging (Electron's `-webkit-app-region`). The shell, sidebar and player are drag
//! regions; anything the user works with is `no_drag`, as `button`, `canvas`, `input` and
//! `.no-drag` are in `index.css`.
//!
//! GPUI has no app regions, so the press itself decides. Every `no_drag` element under the
//! pointer claims the press in the capture phase, which runs before any bubble listener; a drag
//! region starts a window move in the bubble phase only when nothing claimed it. The root resets
//! the claim at the start of each press.

use std::cell::Cell;

use gpui_kit::{Div, InteractiveElement, MouseButton, Styled};

thread_local! {
    static CLAIMED: Cell<bool> = const { Cell::new(false) };
}

/// The window's root element: starts each press unclaimed. It paints first, so its capture
/// listener runs before any other.
pub fn drag_root<E: InteractiveElement>(element: E) -> E {
    element.capture_any_mouse_down(|_, _, _| CLAIMED.set(false))
}

/// Marks a region as window chrome: dragging it moves the window and double-clicking it does
/// what the OS does for a title bar (zoom or minimise on macOS).
pub fn drag_region(element: Div) -> Div {
    element
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if CLAIMED.get() {
                return;
            }
            if event.click_count >= 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        })
        .cursor_default()
}

/// Keeps presses on this element (and everything inside it) from moving the window, like
/// Electron's `.no-drag`.
pub fn no_drag<E: InteractiveElement>(element: E) -> E {
    element.capture_any_mouse_down(|_, _, _| CLAIMED.set(true))
}
