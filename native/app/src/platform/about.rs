//! The About panel and the Dock icon: macOS's standard panel, named, versioned and iconed like
//! the Electron app's, and the same icon Electron sets with `app.dock.setIcon`.

use gpui_kit::App;

/// Playhead's icon, as Electron sets it on the Dock.
#[cfg(target_os = "macos")]
const ICON: &[u8] = include_bytes!("../../../../resources/playhead-icon.png");

#[cfg(target_os = "macos")]
pub fn show(_: &mut App) {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::AllocAnyThread;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSAboutPanelOptionApplicationIcon, NSAboutPanelOptionApplicationName,
        NSAboutPanelOptionApplicationVersion, NSApplication, NSImage,
    };
    use objc2_foundation::{NSData, NSDictionary, NSString};

    // Menu actions run on the main thread.
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(main_thread);
    let name = NSString::from_str("Playhead");
    let version = NSString::from_str(env!("CARGO_PKG_VERSION"));
    // SAFETY: the option keys are AppKit's own constants, read on the main thread.
    let mut keys = unsafe {
        vec![
            NSAboutPanelOptionApplicationName,
            NSAboutPanelOptionApplicationVersion,
        ]
    };
    let mut values: Vec<Retained<AnyObject>> = vec![name.into(), version.into()];
    // Unbundled, AppKit has no icon of its own to show and falls back to a folder.
    let data = NSData::with_bytes(ICON);
    if let Some(icon) = NSImage::initWithData(NSImage::alloc(), &data) {
        // SAFETY: as above.
        keys.push(unsafe { NSAboutPanelOptionApplicationIcon });
        values.push(icon.into());
    }
    let options = NSDictionary::from_retained_objects(&keys, &values);
    // SAFETY: called on the main thread with a dictionary of the documented option keys.
    unsafe { app.orderFrontStandardAboutPanelWithOptions(&options) };
}

/// Puts Playhead's icon on the Dock while running unbundled (a bundle brings its own).
#[cfg(target_os = "macos")]
pub fn set_dock_icon() {
    use objc2::AllocAnyThread;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let data = NSData::with_bytes(ICON);
    let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) else {
        return;
    };
    // SAFETY: called on the main thread with a valid image.
    unsafe { NSApplication::sharedApplication(main_thread).setApplicationIconImage(Some(&image)) };
}

#[cfg(not(target_os = "macos"))]
pub fn set_dock_icon() {}

#[cfg(not(target_os = "macos"))]
pub fn show(_: &mut App) {
    // Only macOS has an application menu with an About item, as in Electron.
}
