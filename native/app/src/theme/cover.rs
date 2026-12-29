//! The playing track's cover as a color for the waveform. `stores::CoverColorStore` finds it.

use std::sync::{PoisonError, RwLock};

use gpui_kit::{Hsla, Rgba};
use playhead_core::desktop_colors::{contrast, Rgb};

use super::palette;

/// Played bars have to stand out from the unplayed ones, which are 3:1 on the ground.
const CONTRAST: f32 = 4.5;
/// The unplayed bars are grey, so a dull cover's color is made this vivid.
const MIN_SATURATION: f32 = 0.5;
/// How far lightness moves at a time until the color reads.
const STEP: f32 = 0.02;

static COVER: RwLock<Option<Rgb>> = RwLock::new(None);

/// Keeps the color of the cover on show. The caller redraws the windows.
pub fn offer(color: Option<Rgb>) {
    *COVER.write().unwrap_or_else(PoisonError::into_inner) = color;
}

/// The cover's color, readable on the theme's ground. `None` without a cover that has one.
pub fn ink() -> Option<Hsla> {
    let color = *COVER.read().unwrap_or_else(PoisonError::into_inner);
    color.map(|color| readable(color, palette::ground()))
}

/// `color` on `ground`: the same hue, lighter or darker by as little as it takes to read.
fn readable(color: Rgb, ground: Hsla) -> Hsla {
    let ground = rgb(ground);
    let step = if contrast([255; 3], ground) >= contrast([0; 3], ground) {
        STEP
    } else {
        -STEP
    };
    let mut ink = super::desktop::hsla(color);
    ink.s = ink.s.max(MIN_SATURATION);
    while contrast(rgb(ink), ground) < CONTRAST && (0.0..=1.0).contains(&(ink.l + step)) {
        ink.l += step;
    }
    ink
}

fn rgb(color: Hsla) -> Rgb {
    let Rgba { r, g, b, .. } = color.into();
    [r, g, b].map(|part| (part * 255.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use playhead_model::settings::Appearance;

    #[test]
    fn every_cover_reads_in_both_themes_and_keeps_its_hue() {
        let covers = [
            [10, 14, 60],
            [90, 10, 10],
            [200, 20, 20],
            [250, 240, 120],
            [120, 100, 80],
            [240, 250, 255],
        ];
        for appearance in [Appearance::Dark, Appearance::Light] {
            let ground = palette::palette_for(appearance).ground;
            for cover in covers {
                let ink = readable(cover, ground);
                assert!(contrast(rgb(ink), rgb(ground)) >= CONTRAST);
                assert!((ink.h - super::super::desktop::hsla(cover).h).abs() < 0.01);
                assert!(ink.s >= MIN_SATURATION);
            }
        }
    }

    #[test]
    fn a_color_that_reads_is_left_alone() {
        let ground = palette::palette_for(Appearance::Dark).ground;
        assert_eq!(rgb(readable([255, 154, 31], ground)), [255, 154, 31]);
    }
}
