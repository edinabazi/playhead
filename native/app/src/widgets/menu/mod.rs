//! Playhead's menus: `components/ui/dropdown.tsx` and `menu-item.tsx` ported one to one, with
//! the shared hover highlight, proximity hover, submenus and each menu's own motion.

mod entry;
mod events;
mod host;
mod item;
mod panel;
mod presence;
mod view;

pub use entry::{MenuEntry, MenuItem, MenuMotion, MenuSpec};
pub use host::{any_open, close, host, install, is_open, open, toggle, MenuHost, Placement};
pub use playhead_model::menu_position::Align;

use gpui_kit::{actions, App, KeyBinding};

actions!(
    playhead_menu,
    [
        SelectPrevious,
        SelectNext,
        SelectFirst,
        SelectLast,
        Confirm,
        Dismiss
    ]
);

pub const CONTEXT: &str = "PlayheadMenu";

/// The dropdown's keys: arrows move (down and right forward, up and left back, wrapping), Home
/// and End jump, Enter and Space choose, Escape closes.
pub fn bind_keys(cx: &mut App) {
    let when = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, when),
        KeyBinding::new("right", SelectNext, when),
        KeyBinding::new("up", SelectPrevious, when),
        KeyBinding::new("left", SelectPrevious, when),
        KeyBinding::new("home", SelectFirst, when),
        KeyBinding::new("end", SelectLast, when),
        KeyBinding::new("enter", Confirm, when),
        KeyBinding::new("space", Confirm, when),
        KeyBinding::new("escape", Dismiss, when),
    ]);
}
