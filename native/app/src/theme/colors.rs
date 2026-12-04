//! The window's own colours: the frame and the page card at the transparency setting's
//! opacity. Everything else comes from `palette`.

use gpui_kit::Hsla;

use super::palette::{alpha, palette};

/// How opaque the window is over the native blur. The transparency setting (0..100) maps onto
/// the frame's opacity with Electron's `clamp(0.15, (t - 0.35) / 0.65, 1)`, so 100 is opaque.
pub fn shell_alpha(app_transparency: f64) -> f32 {
    let t = (app_transparency / 100.0).clamp(0.0, 1.0);
    ((t - 0.35) / 0.65).clamp(0.15, 1.0) as f32
}

/// The window: `frame` at the transparency setting's opacity.
pub fn window_frame(app_transparency: f64) -> Hsla {
    alpha(palette().frame, shell_alpha(app_transparency))
}

/// The page card: `ground` at the same opacity as the frame, so the blur shows through both.
pub fn window_ground(app_transparency: f64) -> Hsla {
    alpha(palette().ground, shell_alpha(app_transparency))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_alpha_matches_the_css_formula() {
        assert_eq!(shell_alpha(100.0), 1.0);
        assert!((shell_alpha(80.0) - 0.6923).abs() < 0.001);
        assert_eq!(shell_alpha(20.0), 0.15);
    }
}
