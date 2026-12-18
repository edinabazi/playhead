//! Opening Playhead at login. The system keeps the answer, so the switch in Settings › General
//! asks it each time rather than storing its own: on macOS the login items (System Settings ›
//! Login Items), on Windows the user's `Run` key, on Linux an XDG autostart entry.

/// Where Playhead stands with the system's login items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginItem {
    Off,
    On,
    /// Turned on, waiting for approval in System Settings › Login Items (macOS only).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    NeedsApproval,
    /// Not an installed app (a development build), or a system without login items.
    Unavailable,
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};

    use super::LoginItem;

    // SMAppService lives in ServiceManagement (macOS 13 and later).
    #[link(name = "ServiceManagement", kind = "framework")]
    extern "C" {}

    fn main_app_service() -> Option<Retained<AnyObject>> {
        let class = AnyClass::get(c"SMAppService")?;
        unsafe { msg_send![class, mainAppService] }
    }

    pub fn status() -> LoginItem {
        let Some(service) = main_app_service() else {
            return LoginItem::Unavailable;
        };
        let status: isize = unsafe { msg_send![&*service, status] };
        match status {
            1 => LoginItem::On,
            2 => LoginItem::NeedsApproval,
            0 => LoginItem::Off,
            _ => LoginItem::Unavailable,
        }
    }

    pub fn set(on: bool) -> bool {
        let Some(service) = main_app_service() else {
            return false;
        };
        let error: *mut *mut AnyObject = std::ptr::null_mut();
        unsafe {
            if on {
                msg_send![&*service, registerAndReturnError: error]
            } else {
                msg_send![&*service, unregisterAndReturnError: error]
            }
        }
    }
}

/// The command that starts this copy, or None for a development build run from Cargo's
/// `target` directory, which shouldn't start at login. The AppImage's own file, not the binary
/// inside its mount, which goes away on exit.
#[cfg(not(target_os = "macos"))]
fn launcher() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let appimage = std::env::var_os("APPIMAGE").map(std::path::PathBuf::from);
        if let Some(appimage) = appimage.filter(|path| path.is_absolute()) {
            return Some(appimage);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let built = exe.components().any(|part| part.as_os_str() == "target");
    (!built).then_some(exe)
}

/// A string value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, named for the
/// app's id, as Playhead 0.4 (Electron) wrote it, so an earlier choice carries over.
#[cfg(target_os = "windows")]
mod windows_run {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
    };

    use super::{launcher, LoginItem};

    const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    const VALUE: PCWSTR = w!("com.playhead.app");

    pub fn status() -> LoginItem {
        if launcher().is_none() {
            return LoginItem::Unavailable;
        }
        // SAFETY: only asks whether the value exists; no buffer is passed.
        let found = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN,
                VALUE,
                RRF_RT_REG_SZ,
                None,
                None,
                None,
            )
        };
        if found.is_ok() {
            LoginItem::On
        } else {
            LoginItem::Off
        }
    }

    pub fn set(on: bool) -> bool {
        if !on {
            // SAFETY: plain value deletion under the user's own key.
            let deleted = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, VALUE) };
            return deleted.is_ok() || deleted == ERROR_FILE_NOT_FOUND;
        }
        let Some(exe) = launcher() else {
            return false;
        };
        let command = HSTRING::from(format!("\"{}\"", exe.display()));
        // REG_SZ counts bytes, with the terminating NUL.
        let bytes = ((command.len() + 1) * 2) as u32;
        // SAFETY: `command` is NUL-terminated and outlives the call; `bytes` matches it.
        let written = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                VALUE,
                REG_SZ.0,
                Some(command.as_ptr().cast()),
                bytes,
            )
        };
        written.is_ok()
    }
}

/// `$XDG_CONFIG_HOME/autostart/playhead.desktop`, which GNOME, KDE and the other XDG desktops
/// start at login.
#[cfg(target_os = "linux")]
mod autostart {
    use std::path::PathBuf;

    use super::{launcher, LoginItem};
    use crate::platform::desktop_entry::quote_exec;

    fn entry_path() -> Option<PathBuf> {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
        Some(config.join("autostart/playhead.desktop"))
    }

    pub fn status() -> LoginItem {
        let (Some(_), Some(path)) = (launcher(), entry_path()) else {
            return LoginItem::Unavailable;
        };
        match std::fs::read_to_string(path) {
            // Desktops turn an entry off with `Hidden=true` rather than deleting it.
            Ok(entry) if !entry.lines().any(|line| line.trim() == "Hidden=true") => LoginItem::On,
            _ => LoginItem::Off,
        }
    }

    pub fn set(on: bool) -> bool {
        let Some(path) = entry_path() else {
            return false;
        };
        if !on {
            return match std::fs::remove_file(&path) {
                Ok(()) => true,
                Err(error) => error.kind() == std::io::ErrorKind::NotFound,
            };
        }
        let Some(exe) = launcher() else {
            return false;
        };
        let entry = format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=Playhead\n\
             Exec={}\n\
             Icon=playhead\n\
             X-GNOME-Autostart-enabled=true\n",
            quote_exec(&exe.to_string_lossy())
        );
        path.parent()
            .is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
            && std::fs::write(&path, entry).is_ok()
    }
}

// Keep the last system answer across dialog openings, including Unavailable for
// development builds. Never persist it as a Playhead preference.
impl gpui_kit::Global for LoginItem {}

/// Read the system setting off the UI thread, optionally changing it first.
pub fn refresh(change: Option<bool>, cx: &mut gpui_kit::App) {
    let previous = cx.try_global::<LoginItem>().copied();
    let task = cx.background_executor().spawn(async move {
        if let Some(on) = change {
            if !set(on) {
                log::warn!("the system refused to change whether Playhead opens at login");
            }
        }
        status()
    });
    cx.spawn(async move |cx| {
        let status = task.await;
        cx.update(|cx| {
            // A slow read from opening Settings must not undo a newer switch change.
            let current = cx.try_global::<LoginItem>().copied();
            if current != Some(status) && (change.is_some() || current == previous) {
                cx.set_global(status);
            }
        });
    })
    .detach();
}

/// Asks the system whether Playhead opens at login.
fn status() -> LoginItem {
    #[cfg(target_os = "macos")]
    return mac::status();
    #[cfg(target_os = "windows")]
    return windows_run::status();
    #[cfg(target_os = "linux")]
    return autostart::status();
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    LoginItem::Unavailable
}

/// Adds Playhead to the login items or takes it off; false when the system refused.
fn set(on: bool) -> bool {
    #[cfg(target_os = "macos")]
    return mac::set(on);
    #[cfg(target_os = "windows")]
    return windows_run::set(on);
    #[cfg(target_os = "linux")]
    return autostart::set(on);
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = on;
        false
    }
}
