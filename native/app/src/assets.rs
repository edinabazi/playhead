//! Bundled assets: Playhead's own icons, images and fonts, falling back to GPUI Kit's component
//! icons so Kit widgets keep theirs.

use std::borrow::Cow;

use gpui_kit::{AssetSource, SharedString};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "assets"]
#[include = "icons/*.svg"]
#[include = "images/*"]
#[include = "fonts/*.ttf"]
struct Embedded;

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        if let Some(file) = Embedded::get(path) {
            return Ok(Some(file.data));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut items: Vec<SharedString> = Embedded::iter()
            .filter(|name| name.starts_with(path))
            .map(|name| SharedString::from(name.into_owned()))
            .collect();
        items.extend(gpui_kit::assets::Assets.list(path)?);
        items.sort();
        items.dedup();
        Ok(items)
    }
}

pub fn font_files() -> Vec<Cow<'static, [u8]>> {
    Embedded::iter()
        .filter(|name| name.starts_with("fonts/") && name.ends_with(".ttf"))
        .filter_map(|name| Embedded::get(&name).map(|file| file.data))
        .collect()
}
