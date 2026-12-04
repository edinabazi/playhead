//! The Electron colour names views still use, each pointed at the design system's palette so
//! the whole app follows it (and the appearance) while views move over one by one. New code
//! uses `palette`'s names; these go in the last step of the design system pass.

use gpui_kit::Hsla;

use super::palette::{self, alpha, palette};

pub fn foreground() -> Hsla {
    palette().ink
}
/// Text on a white (ink) fill.
pub fn background() -> Hsla {
    palette().on_ink
}
pub fn text_secondary() -> Hsla {
    palette().muted
}
pub fn text_tertiary() -> Hsla {
    palette().muted
}
/// Electron's yellow. The 1.0 app draws in ink where Electron used it (the design system keeps
/// the brand yellow out of the interface).
pub fn primary() -> Hsla {
    palette().ink
}
pub fn primary_foreground() -> Hsla {
    palette().on_ink
}
pub fn primary_alpha(value: f32) -> Hsla {
    alpha(palette().ink, value)
}
pub fn menu_item_foreground() -> Hsla {
    palette().ink
}
pub fn menu_hover() -> Hsla {
    palette().wash
}
pub fn menu_background() -> Hsla {
    palette().glass
}
pub fn menu_border() -> Hsla {
    palette().hairline
}
pub fn border() -> Hsla {
    palette().hairline
}
pub fn input() -> Hsla {
    palette().wash
}
pub fn surface_active() -> Hsla {
    palette().wash
}
pub fn surface_hover() -> Hsla {
    palette().hover
}
/// The sidebar sits straight on the window: no fill of its own.
pub fn sidebar_background() -> Hsla {
    alpha(palette().frame, 0.0)
}
pub fn panel_glass() -> Hsla {
    palette().glass
}
pub fn popover_background() -> Hsla {
    palette().glass
}

/// Ink at `alpha`: the Electron views' white overlays, which follow the theme this way.
pub fn white(value: f32) -> Hsla {
    alpha(palette().ink, value)
}

/// Shadows and scrims: black in both themes.
pub fn black(value: f32) -> Hsla {
    Hsla {
        h: 0.0,
        s: 0.0,
        l: 0.0,
        a: value,
    }
}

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

/// The level meters' panel and labels.
pub fn meter_background() -> Hsla {
    palette().frame
}
pub fn meter_label() -> Hsla {
    palette().muted
}

pub fn sound_panel_background() -> Hsla {
    palette().ground
}

/// The LIM badge while the limiter works: a danger word in a hairline ring, no fill.
pub fn limiter_active() -> (Hsla, Hsla, Hsla) {
    let danger = palette::danger();
    (alpha(danger, 0.6), alpha(danger, 0.0), danger)
}

pub fn danger_hover() -> Hsla {
    palette::danger()
}
pub fn search_background() -> Hsla {
    palette().ground
}
pub fn dialog_background() -> Hsla {
    palette().ground
}
pub fn tile_background() -> Hsla {
    palette().wash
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
