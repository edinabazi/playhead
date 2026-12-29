//! Keeps the palette on what the Theme setting asks for: Light, Dark, the system's of the two when
//! it is Auto, or the desktop's own colours.

use gpui_kit::{App, WindowAppearance};
use playhead_model::settings::ThemePreference;

use super::{desktop, palette};

/// Applies `preference` against the system's appearance, redrawing every window if it changed.
/// Called when the settings change, when the system switches between light and dark and when the
/// desktop's colours change.
pub fn follow(preference: ThemePreference, cx: &mut App) {
    let system_is_dark = matches!(
        cx.window_appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    );
    let worn = (preference == ThemePreference::Desktop)
        .then(|| desktop::look(system_is_dark))
        .flatten();
    let changed = match worn {
        Some((appearance, palette)) => palette::show(appearance, Some(palette)),
        None => palette::show(preference.resolve(system_is_dark), None),
    };
    if changed {
        if let Err(error) = super::component::install(cx) {
            log::warn!("Could not rebuild the Kit theme: {error}");
        }
        cx.refresh_windows();
    }
}
