//! The desktop's own colours (`playhead_core::desktop_colors`) as a Playhead palette. The file names
//! a few roles; everything else keeps the distance from `ground` it has in Playhead's own themes.

use std::sync::{PoisonError, RwLock};

use gpui_kit::{Hsla, Rgba, SharedString};
use playhead_core::desktop_colors::{contrast, DesktopColors, Look, Rgb};
use playhead_model::settings::Appearance;

use super::palette::{alpha, appearance, palette_for, Palette};

/// WCAG's contrast for text, and for lines and marks.
const TEXT_CONTRAST: f32 = 4.5;
const MARK_CONTRAST: f32 = 3.0;
/// Steps a colour takes towards black or white until it reads.
const STEPS: u8 = 32;
/// A longer name doesn't fit a segment in Settings.
const MAX_LABEL_CHARS: usize = 10;

struct Offer {
    name: SharedString,
    dark: Option<Palette>,
    light: Option<Palette>,
}

/// What the desktop offers now, whether or not it is the chosen theme.
static OFFER: RwLock<Option<Offer>> = RwLock::new(None);

/// Keeps what the desktop offers. The caller follows with `follow_theme`.
pub fn offer(colors: Option<DesktopColors>) {
    let offer = colors.map(|colors| Offer {
        name: if colors.name.chars().count() <= MAX_LABEL_CHARS {
            colors.name.into()
        } else {
            "Desktop".into()
        },
        dark: colors.dark.map(|look| palette(&look, Appearance::Dark)),
        light: colors.light.map(|look| palette(&look, Appearance::Light)),
    });
    *OFFER.write().unwrap_or_else(PoisonError::into_inner) = offer;
}

/// The name to call the desktop's theme by, when it offers one.
pub fn name() -> Option<SharedString> {
    let offer = OFFER.read().unwrap_or_else(PoisonError::into_inner);
    offer.as_ref().map(|offer| offer.name.clone())
}

/// The palette for a preview of the theme: the one worn, or the first there is.
pub fn preview() -> Option<Palette> {
    look(appearance() == Appearance::Dark).map(|(_, palette)| palette)
}

/// The desktop's palette for the system's appearance. A desktop that offers one look is in it.
pub fn look(system_is_dark: bool) -> Option<(Appearance, Palette)> {
    let offer = OFFER.read().unwrap_or_else(PoisonError::into_inner);
    let offer = offer.as_ref()?;
    let dark = offer.dark.map(|palette| (Appearance::Dark, palette));
    let light = offer.light.map(|palette| (Appearance::Light, palette));
    if system_is_dark {
        dark.or(light)
    } else {
        light.or(dark)
    }
}

fn palette(look: &Look, appearance: Appearance) -> Palette {
    let dark = appearance == Appearance::Dark;
    let pick = |in_dark: f32, in_light: f32| if dark { in_dark } else { in_light };
    let ground = look.background;
    let ink = readable(look.text, &[ground], TEXT_CONTRAST);
    let off_ground = |amount: f32| mix(ground, ink, amount);

    let frame = look
        .sidebar
        .or(look.chrome)
        .unwrap_or_else(|| off_ground(pick(0.04, 0.05)));
    let wash = off_ground(pick(0.08, 0.07));
    // Words stand on all three.
    let grounds = [ground, frame, wash];
    let ink = readable(ink, &grounds, TEXT_CONTRAST);
    let muted = look.text_muted.unwrap_or_else(|| off_ground(0.6));
    let brand = readable(look.accent, &grounds, TEXT_CONTRAST);
    let ink_at = |amount: f32| alpha(hsla(ink), amount);

    Palette {
        frame: hsla(frame),
        ground: hsla(ground),
        ink: hsla(ink),
        on_ink: hsla(ground),
        muted: hsla(readable(muted, &grounds, TEXT_CONTRAST)),
        faint: hsla(off_ground(pick(0.26, 0.18))),
        line_strong: hsla(readable(
            look.border.unwrap_or_else(|| off_ground(0.4)),
            &[ground],
            MARK_CONTRAST,
        )),
        hairline: ink_at(pick(0.10, 0.09)),
        wash: hsla(wash),
        hover: hsla(off_ground(pick(0.05, 0.04))),
        wash_tint: ink_at(pick(0.09, 0.07)),
        hover_tint: ink_at(pick(0.05, 0.04)),
        card: hsla(off_ground(0.025)),
        // Sunk into the card it sits on, as the window's frame may be the lighter of the two.
        segment_track: hsla(if dark { mix(ground, [0; 3], 0.35) } else { wash }),
        segment_thumb: hsla(if dark { off_ground(0.14) } else { ground }),
        glass: alpha(hsla(off_ground(pick(0.03, 0.0))), 0.96),
        danger: match look.error {
            Some(error) => hsla(readable(error, &[ground], TEXT_CONTRAST)),
            None => palette_for(appearance).danger,
        },
        brand: hsla(brand),
        on_brand: hsla(readable(
            look.accent_text.unwrap_or(ground),
            &[brand],
            TEXT_CONTRAST,
        )),
        // Shadows, the scrim, SoundCloud's orange and the marker colours stay Playhead's.
        ..*palette_for(appearance)
    }
}

/// `color`, moved towards black or white as little as it takes to reach `least` on every one of
/// `grounds`; the end that reads best when neither gets there.
fn readable(color: Rgb, grounds: &[Rgb], least: f32) -> Rgb {
    let lowest = |color: Rgb| {
        grounds
            .iter()
            .map(|ground| contrast(color, *ground))
            .fold(f32::INFINITY, f32::min)
    };
    let ends = [[255; 3], [0; 3]];
    (0..=STEPS)
        .flat_map(|step| ends.map(|end| mix(color, end, f32::from(step) / f32::from(STEPS))))
        .find(|candidate| lowest(*candidate) >= least)
        .unwrap_or_else(|| {
            if lowest(ends[0]) >= lowest(ends[1]) {
                ends[0]
            } else {
                ends[1]
            }
        })
}

fn mix(from: Rgb, to: Rgb, amount: f32) -> Rgb {
    let channel = |at: usize| {
        let (from, to) = (f32::from(from[at]), f32::from(to[at]));
        (from + (to - from) * amount).round() as u8
    };
    [channel(0), channel(1), channel(2)]
}

pub(super) fn hsla([r, g, b]: Rgb) -> Hsla {
    let part = |channel: u8| f32::from(channel) / 255.0;
    Rgba {
        r: part(r),
        g: part(g),
        b: part(b),
        a: 1.0,
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: Look = Look {
        background: [0x16, 0x13, 0x1a],
        text: [0xe8, 0xe1, 0xea],
        accent: [0xd4, 0xbb, 0xff],
        chrome: None,
        sidebar: None,
        text_muted: None,
        border: None,
        accent_text: None,
        error: None,
    };
    const LIGHT: Look = Look {
        background: [0xf9, 0xf9, 0xff],
        text: [0x19, 0x1c, 0x22],
        accent: [0x4b, 0x67, 0x23],
        sidebar: Some([0xf2, 0xf3, 0xfd]),
        border: Some([0x72, 0x77, 0x85]),
        accent_text: Some([0xff, 0xff, 0xff]),
        ..DARK
    };

    fn rgb(color: Hsla) -> Rgb {
        let Rgba { r, g, b, .. } = color.into();
        [r, g, b].map(|part| (part * 255.0).round() as u8)
    }

    fn assert_reads(palette: &Palette) {
        let on = |color: Hsla, ground: Hsla| contrast(rgb(color), rgb(ground));
        for ground in [palette.ground, palette.frame, palette.wash] {
            for text in [palette.ink, palette.muted, palette.brand] {
                assert!(on(text, ground) >= TEXT_CONTRAST - 0.05);
            }
        }
        assert!(on(palette.on_ink, palette.ink) >= TEXT_CONTRAST - 0.05);
        assert!(on(palette.on_brand, palette.brand) >= TEXT_CONTRAST - 0.05);
        assert!(on(palette.danger, palette.ground) >= TEXT_CONTRAST - 0.05);
        assert!(on(palette.line_strong, palette.ground) >= MARK_CONTRAST - 0.05);
    }

    #[test]
    fn colors_that_read_are_worn_as_written() {
        let worn = palette(&LIGHT, Appearance::Light);
        assert_eq!(rgb(worn.ground), LIGHT.background);
        assert_eq!(rgb(worn.frame), [0xf2, 0xf3, 0xfd]);
        assert_eq!(rgb(worn.ink), LIGHT.text);
        assert_eq!(rgb(worn.brand), LIGHT.accent);
        assert_eq!(rgb(worn.on_brand), [0xff, 0xff, 0xff]);
        assert_reads(&worn);
    }

    #[test]
    fn three_colors_are_enough() {
        let worn = palette(&DARK, Appearance::Dark);
        assert_eq!(rgb(worn.brand), DARK.accent);
        assert_eq!(worn.danger, palette_for(Appearance::Dark).danger);
        assert_reads(&worn);
    }

    #[test]
    fn colors_too_close_to_the_ground_are_moved_until_they_read() {
        let faint = Look {
            text: [0x50, 0x50, 0x50],
            accent: [0x20, 0x18, 0x40],
            text_muted: Some([0x30, 0x30, 0x30]),
            border: Some([0x18, 0x18, 0x18]),
            accent_text: Some([0x20, 0x18, 0x40]),
            error: Some([0x40, 0x00, 0x00]),
            ..DARK
        };
        assert_reads(&palette(&faint, Appearance::Dark));
        let pale = Look {
            text: [0xb0, 0xb0, 0xb0],
            accent: [0xff, 0xff, 0x00],
            ..LIGHT
        };
        assert_reads(&palette(&pale, Appearance::Light));
    }
}
