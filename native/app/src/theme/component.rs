//! GPUI Kit's own theme, set from Playhead's tokens (`index.css`) so its inputs, tooltips and
//! scrollbars are drawn dark. `gpui_component::init` starts in Light mode; without this, any Kit
//! widget falls back to white surfaces and black text.

use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeConfig};
use gpui_kit::{px, App};

use super::fonts::{mono_family, sans_family};

const PLAYHEAD_DARK: &str = include_str!("../../assets/theme/playhead-dark.json");

/// Installs the Playhead theme as both the light and the dark theme, so following the system's
/// appearance can never bring Kit's light colours back.
pub fn install(cx: &mut App) -> Result<(), serde_json::Error> {
    let config: Rc<ThemeConfig> = Rc::new(serde_json::from_str(PLAYHEAD_DARK)?);
    Theme::update(cx, |theme| {
        theme.light_theme = config.clone();
        theme.dark_theme = config.clone();
        theme.apply_config(&config);
        theme.font_family = sans_family();
        theme.mono_font_family = mono_family();
        theme.mono_font_size = px(12.0);
    });
    Ok(())
}
