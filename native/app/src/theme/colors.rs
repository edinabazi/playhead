//! The window's own colour: the page at the transparency setting's opacity. Everything else
//! comes from `palette`.

use gpui_kit::Hsla;
use playhead_model::settings::TRANSPARENCY_RANGE;

use super::palette::{alpha, palette};

/// How opaque the window is over macOS's native blur: linear `0.75..=1.0` so muted text stays
/// legible over bright wallpapers, and fully opaque (`1.0`) on Windows and Linux.
pub fn shell_alpha(app_transparency: f64) -> f32 {
    if !cfg!(target_os = "macos") {
        return 1.0;
    }
    let (min, max) = TRANSPARENCY_RANGE;
    (app_transparency.clamp(min, max) / 100.0) as f32
}

/// The page: `ground` at that opacity, so the blur shows through on macOS.
pub fn window_ground(app_transparency: f64) -> Hsla {
    alpha(palette().ground, shell_alpha(app_transparency))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_alpha_clamps_to_readable_floor() {
        assert_eq!(shell_alpha(100.0), 1.0);
        if cfg!(target_os = "macos") {
            assert!((shell_alpha(85.0) - 0.85).abs() < 1e-6);
            assert_eq!(shell_alpha(75.0), 0.75);
            assert_eq!(shell_alpha(45.0), 0.75);
            assert_eq!(shell_alpha(20.0), 0.75);
        } else {
            assert_eq!(shell_alpha(85.0), 1.0);
            assert_eq!(shell_alpha(75.0), 1.0);
        }
    }
}
