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
        if let Some(icon) = stroked_icon(path) {
            return Ok(Some(icon));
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

/// `icons/stroke-1.5/x.svg`: a bundled icon drawn with another stroke width, for the places the
/// renderer passes `strokeWidth` (menu items go from 1.5 to 2 when lit).
fn stroked_icon(path: &str) -> Option<Cow<'static, [u8]>> {
    let rest = path.strip_prefix("icons/stroke-")?;
    let (width, name) = rest.split_once('/')?;
    let file = Embedded::get(&format!("icons/{name}"))?;
    let svg = std::str::from_utf8(&file.data).ok()?;
    let svg = svg.replace("stroke-width=\"1.5\"", &format!("stroke-width=\"{width}\""));
    Some(Cow::Owned(svg.into_bytes()))
}

pub fn font_files() -> Vec<Cow<'static, [u8]>> {
    Embedded::iter()
        .filter(|name| name.starts_with("fonts/") && name.ends_with(".ttf"))
        .filter_map(|name| Embedded::get(&name).map(|file| file.data))
        .collect()
}
