//! Keeps the palette on the appearance the Theme setting asks for: Light, Dark, or the system's
//! when it is Auto.

use gpui_kit::{App, WindowAppearance};
use playhead_model::settings::ThemePreference;

use super::palette;

/// Applies `preference` against the system's appearance, redrawing every window if it changed.
/// Called when the settings change and when the system switches between light and dark.
pub fn follow(preference: ThemePreference, cx: &mut App) {
    let system_is_dark = matches!(
        cx.window_appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    );
    let next = preference.resolve(system_is_dark);
    if next != palette::appearance() {
        palette::set_appearance(next);
        if let Err(error) = super::component::install(cx) {
            log::warn!("Could not rebuild the Kit theme: {error}");
        }
        cx.refresh_windows();
    }
}
