//! Moving a file to the Trash (the Recycle Bin on Windows), where it can still be put back.
//! Linux does it through `gio trash`, the freedesktop.org trash GNOME and most desktops share;
//! without `gio`, callers offer removing from the library instead.

/// What this platform calls the place deleted files wait, for menus and messages.
pub const NAME: &str = if cfg!(target_os = "windows") {
    "Recycle Bin"
} else {
    "Trash"
};

/// Whether this platform can move files to the Trash.
pub fn supported() -> bool {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    return true;
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    gio().is_some()
}

#[cfg(target_os = "macos")]
pub fn move_to_trash(path: &std::path::Path) -> Result<(), String> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};

    let path = path.to_str().ok_or("The path is not valid UTF-8")?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|error| error.localizedDescription().to_string())
}

/// The shell's own delete with undo allowed, which is what Explorer's Delete does, without its
/// dialogs.
#[cfg(target_os = "windows")]
pub fn move_to_trash(path: &std::path::Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;

    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
        SHFILEOPSTRUCTW,
    };

    // A list of paths, each ending in a NUL and the list in another.
    let from: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    let mut operation = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        ..Default::default()
    };
    // SAFETY: `from` outlives the call and is double-NUL terminated as the API requires.
    let code = unsafe { SHFileOperationW(&mut operation) };
    if code != 0 {
        return Err(format!("Windows error {code:#x}"));
    }
    if operation.fAnyOperationsAborted.as_bool() {
        return Err("Windows stopped the move".into());
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn move_to_trash(path: &std::path::Path) -> Result<(), String> {
    let gio = gio().ok_or("There is no Trash on this system")?;
    let output = std::process::Command::new(gio)
        .arg("trash")
        .arg("--")
        .arg(path)
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(if message.is_empty() {
        format!("gio trash failed ({})", output.status)
    } else {
        message
    })
}

/// `gio` on `PATH`.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn gio() -> Option<std::path::PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join("gio"))
        .find(|candidate| candidate.is_file())
}
