//! GPUI Kit's own theme, built from Playhead's palette so the Kit widgets the app still uses
//! (text inputs, a few tooltips, scrollbars) draw in the design system's colours, light or dark.
//! `gpui_component::init` starts in Kit's Light mode; without this, Kit falls back to its own
//! surfaces and text. It is installed at start-up and again whenever the appearance switches.

use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeConfig};
use gpui_kit::{px, App, Hsla, Rgba};
use playhead_model::settings::Appearance;
use serde_json::{json, Map, Value};

use super::fonts::{mono_family, sans_family};
use super::palette::{self, alpha, palette};

/// Kit's base type size and its mono size (scrollbars and inputs read these).
const FONT_SIZE: f32 = 13.0;
const MONO_FONT_SIZE: f32 = 12.0;
/// Selected text: ink at this alpha, so the selection reads in both themes.
const SELECTION_ALPHA: f32 = 0.2;
/// Scrollbar thumbs, resting and hovered.
const THUMB_ALPHA: f32 = 0.16;
const THUMB_HOVER_ALPHA: f32 = 0.28;

fn hex(color: Hsla) -> String {
    let Rgba { r, g, b, a } = color.into();
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        byte(r),
        byte(g),
        byte(b),
        byte(a)
    )
}

/// The Kit colours, each from a palette token.
fn colors() -> Map<String, Value> {
    let p = palette();
    let clear = alpha(p.ink, 0.0);
    let danger = palette::danger();
    let pairs: [(&str, Hsla); 44] = [
        ("background", p.ground),
        ("foreground", p.ink),
        ("caret", p.ink),
        ("border", p.hairline),
        ("input.border", p.hairline),
        ("ring", p.line_strong),
        ("muted.background", p.wash),
        ("muted.foreground", p.muted),
        ("accent.background", p.wash),
        ("accent.foreground", p.ink),
        ("popover.background", p.glass),
        ("popover.foreground", p.ink),
        ("selection.background", alpha(p.ink, SELECTION_ALPHA)),
        ("overlay", p.scrim),
        ("window.border", p.hairline),
        ("primary.background", p.ink),
        ("primary.hover.background", p.ink),
        ("primary.active.background", p.ink),
        ("primary.foreground", p.on_ink),
        ("secondary.background", p.wash),
        ("secondary.hover.background", p.hover),
        ("secondary.active.background", p.wash),
        ("secondary.foreground", p.ink),
        ("danger.background", danger),
        ("danger.hover.background", danger),
        ("danger.active.background", danger),
        ("danger.foreground", p.on_ink),
        ("list.background", clear),
        ("list.active.background", p.wash),
        ("list.active.border", clear),
        ("list.hover.background", p.hover),
        ("list.highlight.foreground", p.ink),
        ("scrollbar.background", clear),
        ("scrollbar.thumb.background", alpha(p.ink, THUMB_ALPHA)),
        (
            "scrollbar.thumb.hover.background",
            alpha(p.ink, THUMB_HOVER_ALPHA),
        ),
        ("drag.border", p.ink),
        ("drop_target.background", p.wash_tint),
        ("skeleton.background", p.wash),
        ("switch.background", p.line_strong),
        ("switch.thumb.background", p.ground),
        ("slider.background", p.ink),
        ("slider.thumb.background", p.ink),
        ("title_bar.background", clear),
        ("title_bar.border", clear),
    ];
    pairs
        .into_iter()
        .map(|(key, color)| (key.to_string(), Value::String(hex(color))))
        .collect()
}

fn config() -> Result<ThemeConfig, serde_json::Error> {
    let mode = match palette::appearance() {
        Appearance::Dark => "dark",
        Appearance::Light => "light",
    };
    serde_json::from_value(json!({
        "name": "Playhead",
        "mode": mode,
        "font.size": FONT_SIZE,
        "radius": super::RADIUS_SM as usize,
        "radius.lg": super::RADIUS_LG as usize,
        "shadow": true,
        "colors": Value::Object(colors()),
    }))
}

/// Installs the palette's current appearance as both Kit's light and dark theme, so following
/// the system's appearance can never bring Kit's own colours back.
pub fn install(cx: &mut App) -> Result<(), serde_json::Error> {
    let config: Rc<ThemeConfig> = Rc::new(config()?);
    Theme::update(cx, |theme| {
        theme.light_theme = config.clone();
        theme.dark_theme = config.clone();
        theme.mode = config.mode;
        theme.apply_config(&config);
        theme.font_family = sans_family();
        theme.mono_font_family = mono_family();
        theme.mono_font_size = px(MONO_FONT_SIZE);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_writes_rgba() {
        let red: Hsla = gpui_kit::rgba(0xff00_0080).into();
        assert_eq!(hex(red), "#ff000080");
    }

    #[test]
    fn both_appearances_parse() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            palette::set_appearance(appearance);
            if let Err(error) = config() {
                panic!("{error}");
            }
        }
        palette::set_appearance(Appearance::Dark);
    }
}
