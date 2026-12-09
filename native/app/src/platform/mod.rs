//! Names and behaviour that differ per operating system.

/// What the system file manager is called in "Show in …" and "remove copies in …".
pub fn file_manager_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "Finder"
    } else if cfg!(target_os = "windows") {
        "Explorer"
    } else {
        "your file manager"
    }
}

pub mod about;
pub mod airplay;
pub mod bug_report;
pub mod deep_link;
#[cfg(any(target_os = "linux", test))]
pub mod desktop_entry;
pub mod discord;
pub mod login_item;
pub mod menu;
pub mod menubar;
pub mod now_playing;
pub mod open_files;
pub mod single_instance;
pub mod trash;
#[cfg(target_os = "windows")]
pub mod tray;
#[cfg(target_os = "windows")]
pub mod win32;
