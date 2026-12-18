//! Fonts. Electron uses the system UI font on macOS and Inter elsewhere, with Geist Mono for
//! numbers and counts.

use gpui_kit::{App, SharedString};

/// The bundled file names its family "Geist Mono Medium" (name ID 1) and has no typographic
/// family entry, so "Geist Mono" matches nothing and falls back to the system font.
pub const MONO_FAMILY: &str = "Geist Mono Medium";

/// The UI font family for this platform.
pub fn sans_family() -> SharedString {
    if cfg!(target_os = "macos") {
        ".SystemUIFont".into()
    } else {
        "Inter".into()
    }
}

pub fn mono_family() -> SharedString {
    MONO_FAMILY.into()
}

/// Registers the bundled font files with GPUI's text system.
pub fn register(cx: &mut App) -> anyhow::Result<()> {
    let fonts = crate::assets::font_files();
    cx.text_system().add_fonts(fonts)?;
    Ok(())
}
