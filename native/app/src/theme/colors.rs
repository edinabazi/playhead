//! Colours from `index.css` (`:root` and `@theme`).

use gpui_kit::{rgb, rgba, Hsla};

pub fn foreground() -> Hsla {
    rgb(0xffffff).into()
}
/// `--background`: the near-black the window is painted on, used for text on white.
pub fn background() -> Hsla {
    rgb(0x050503).into()
}
/// `--text-secondary`, `--muted-foreground`.
pub fn text_secondary() -> Hsla {
    rgb(0xa6a6a2).into()
}
/// `--text-tertiary`.
pub fn text_tertiary() -> Hsla {
    rgb(0x787672).into()
}
/// `--brand-primary`.
pub fn primary() -> Hsla {
    rgb(0xffff00).into()
}
pub fn primary_foreground() -> Hsla {
    rgb(0x353500).into()
}
/// `--menu-item-foreground`.
pub fn menu_item_foreground() -> Hsla {
    rgb(0xb6b6b2).into()
}
pub fn menu_hover() -> Hsla {
    white(0.14)
}
/// The menus' `bg-[rgba(10,10,10,0.96)]`.
pub fn menu_background() -> Hsla {
    rgba(0x0a0a_0af5).into()
}
/// Menus' `border-border/60`.
pub fn menu_border() -> Hsla {
    white(0.12)
}
pub fn border() -> Hsla {
    white(0.2)
}
pub fn input() -> Hsla {
    white(0.16)
}
/// `--surface-track-active`.
pub fn surface_active() -> Hsla {
    white(0.15)
}
/// `--surface-track-hover`.
pub fn surface_hover() -> Hsla {
    white(0.045)
}
/// The sidebar card: `bg-[rgba(0,0,0,0.2)]`.
pub fn sidebar_background() -> Hsla {
    black(0.2)
}
/// Menus and dialogs: `--panel-glass`.
pub fn panel_glass() -> Hsla {
    rgba(0x0000_009e).into()
}
pub fn popover_background() -> Hsla {
    rgba(0x1c1c_1bf5).into()
}

pub fn white(alpha: f32) -> Hsla {
    Hsla {
        h: 0.0,
        s: 0.0,
        l: 1.0,
        a: alpha,
    }
}

pub fn black(alpha: f32) -> Hsla {
    Hsla {
        h: 0.0,
        s: 0.0,
        l: 0.0,
        a: alpha,
    }
}

pub fn primary_alpha(alpha: f32) -> Hsla {
    let mut color = primary();
    color.a = alpha;
    color
}

/// The window tint over the native blur. Electron's `html.native-backdrop .app-shell` maps the
/// transparency setting (0..100) onto the tint's opacity with
/// `clamp(0.15, (t - 0.35) / 0.65, 1)`, so 100 is fully opaque and low values let the blur show.
pub fn shell_alpha(app_transparency: f64) -> f32 {
    let t = (app_transparency / 100.0).clamp(0.0, 1.0);
    ((t - 0.35) / 0.65).clamp(0.15, 1.0) as f32
}

pub fn shell_top(alpha: f32) -> Hsla {
    let mut color: Hsla = rgb(0x141413).into();
    color.a = alpha;
    color
}

pub fn shell_bottom(alpha: f32) -> Hsla {
    let mut color: Hsla = rgb(0x0c0c0b).into();
    color.a = alpha;
    color
}

/// Marker colours, close to rekordbox and Serato hot cues (`marker-colors.ts`).
pub fn marker_color(color: Option<playhead_model::records::MarkerColor>) -> Hsla {
    use playhead_model::records::MarkerColor;
    let hex = match color.unwrap_or_default() {
        MarkerColor::Yellow => 0xffff00,
        MarkerColor::Orange => 0xff9a1f,
        MarkerColor::Red => 0xff4545,
        MarkerColor::Pink => 0xff5fc4,
        MarkerColor::Purple => 0xa874ff,
        MarkerColor::Blue => 0x3d8bff,
        MarkerColor::Cyan => 0x2fe0e0,
        MarkerColor::Green => 0x45e070,
    };
    gpui_kit::rgb(hex).into()
}

/// The level meters' panel (`meter-drawing.ts`).
pub fn meter_background() -> Hsla {
    rgb(0x0a0a09).into()
}

/// The level meters' L/R and dB labels.
pub fn meter_label() -> Hsla {
    rgb(0x8a8884).into()
}

/// The Sound panel (`bg-[rgba(10,10,10,0.96)]`).
pub fn sound_panel_background() -> Hsla {
    rgba(0x0a0a_0af5).into()
}

/// The LIM badge while the limiter works: border `red-400/60`, fill `red-500/15`, text
/// `red-300`.
pub fn limiter_active() -> (Hsla, Hsla, Hsla) {
    (
        rgba(0xf871_7199).into(),
        rgba(0xef44_4426).into(),
        rgb(0xfca5a5).into(),
    )
}

/// Destructive buttons: Tailwind v4 `red-500`, `red-400` on hover.
pub fn danger() -> Hsla {
    rgb(0xfb2c36).into()
}
pub fn danger_hover() -> Hsla {
    rgb(0xff6467).into()
}
/// The search panel: `bg-[rgba(8,8,8,0.97)]`.
pub fn search_background() -> Hsla {
    rgba(0x0808_08fd).into()
}
/// Dialog panels: `bg-[rgba(10,10,10,0.96)]` with `backdrop-blur-3xl`. GPUI has no backdrop
/// blur, so the panel is nearly opaque to hide the app under it the way the blur does.
pub fn dialog_background() -> Hsla {
    rgba(0x0a0a_0afc).into()
}
/// The folder toast's initial tile: `bg-white/10`.
pub fn tile_background() -> Hsla {
    white(0.1)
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
