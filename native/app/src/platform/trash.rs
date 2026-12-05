//! Moving a file to the Trash, where it can still be put back. Only macOS can do this here;
//! elsewhere callers offer removing from the library instead.

/// Whether this platform can move files to the Trash.
pub fn supported() -> bool {
    cfg!(target_os = "macos")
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

#[cfg(not(target_os = "macos"))]
pub fn move_to_trash(_path: &std::path::Path) -> Result<(), String> {
    Err("Moving to the Trash isn't available on this platform".into())
}
