//! The design system's colours (`tokens.json` in the Playhead design system), dark and light.
//! Views call the functions below; the palette they read follows the app's appearance, which
//! [`show`] switches at run time, or is the desktop's own (`theme::desktop`). A global keeps the
//! ~150 views free of a theme argument: GPUI re-renders every window when the appearance changes,
//! so each read is current.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, PoisonError, RwLock};

use gpui_kit::{rgb, rgba, Hsla};
use playhead_model::records::MarkerColor;
use playhead_model::settings::{Appearance, WaveformColor};

#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    /// The window, the sidebar column and a dialog's sidebar.
    pub frame: Hsla,
    /// The page card, dialogs and menus' base. Content sits on it.
    pub ground: Hsla,
    /// Text and icons that matter; the one filled button; played waveform bars.
    pub ink: Hsla,
    /// Text and icons on an ink fill.
    pub on_ink: Hsla,
    /// Secondary lines, artists, times, counts, resting icons. At least 4.5:1 everywhere.
    pub muted: Hsla,
    /// Placeholders and the loading waveform. Never text.
    pub faint: Hsla,
    /// The unplayed waveform, a switch's track when off, a slider's rail. 3:1 on ground.
    pub line_strong: Hsla,
    /// 1 px rules: the page card's edge, under a column head, the edge of glass.
    pub hairline: Hsla,
    /// The selected row, a segmented control's track, a field's fill.
    pub wash: Hsla,
    /// What the pointer is over.
    pub hover: Hsla,
    /// `wash` and `hover` on a see-through surface (the frame, the page card while the window
    /// is translucent): ink at a low alpha, which tints what is behind instead of covering it.
    pub wash_tint: Hsla,
    pub hover_tint: Hsla,
    /// A settings section's card: a step off `ground`, edged with `hairline`.
    pub card: Hsla,
    /// A segmented control's track and the pill on its chosen option (`frame` and `wash` in
    /// dark; `wash` and `ground` in light, where the pill also casts `shadow_raised`).
    pub segment_track: Hsla,
    pub segment_thumb: Hsla,
    /// `shadow-raised`: a knob or a chosen segment lifted off light surfaces. Clear in dark.
    pub shadow_raised: Hsla,
    /// Menus, tooltips and toasts over content: near-opaque, so what is under them never
    /// competes with their words (there is no blur inside a window to soften it).
    pub glass: Hsla,
    /// Behind a dialog.
    pub scrim: Hsla,
    /// A destructive action's word. Never a fill.
    pub danger: Hsla,
    /// Brand yellow for enabled/active player states (`#ffff00` in dark, high-contrast gold in light).
    pub brand: Hsla,
    /// Text and icons on a `brand` fill (e.g. Repeat-1 badge).
    pub on_brand: Hsla,
    /// SoundCloud's orange, for the badge on a SoundCloud track's cover; the same in both themes.
    pub soundcloud: Hsla,
    /// `shadow-floating` and `shadow-overlay`: their colour; offsets live in `metrics`.
    pub shadow_floating: Hsla,
    pub shadow_overlay: Hsla,
    pub(super) markers: [Hsla; 8],
}

fn hex(value: u32) -> Hsla {
    rgb(value).into()
}

fn hexa(value: u32) -> Hsla {
    rgba(value).into()
}

static DARK: LazyLock<Palette> = LazyLock::new(|| Palette {
    frame: hex(0x131313),
    ground: hex(0x1c1c1c),
    ink: hex(0xededed),
    on_ink: hex(0x1c1c1c),
    muted: hex(0x949494),
    faint: hex(0x525252),
    line_strong: hex(0x6b6b6b),
    // Translucent white (~10%) so borders match #333333 on opaque #1c1c1c and blend cleanly
    // over bright wallpapers on translucent macOS windows.
    hairline: hexa(0xffff_ff1a),
    wash: hex(0x2d2d2d),
    hover: hex(0x262626),
    wash_tint: hexa(0xffff_ff17),
    hover_tint: hexa(0xffff_ff0d),
    card: hex(0x212121),
    segment_track: hex(0x131313),
    segment_thumb: hex(0x2d2d2d),
    shadow_raised: hexa(0x0000_0000),
    glass: hexa(0x2222_22f5),
    scrim: hexa(0x0000_0080),
    danger: hex(0xff6467),
    brand: hex(0xffff00),
    on_brand: hex(0x353500),
    soundcloud: hex(0xff5500),
    shadow_floating: hexa(0x0000_0066),
    shadow_overlay: hexa(0x0000_008c),
    markers: [
        0xffff00, 0xff9a1f, 0xff4545, 0xff5fc4, 0xa874ff, 0x3d8bff, 0x2fe0e0, 0x45e070,
    ]
    .map(hex),
});

static LIGHT: LazyLock<Palette> = LazyLock::new(|| Palette {
    frame: hex(0xf4f4f4),
    ground: hex(0xffffff),
    ink: hex(0x171717),
    on_ink: hex(0xffffff),
    muted: hex(0x6b6b6b),
    faint: hex(0xd4d4d4),
    line_strong: hex(0x9e9e9e),
    // Translucent black (~9%) so borders match #e8e8e8 on opaque #ffffff and blend cleanly
    // on translucent light windows.
    hairline: hexa(0x0000_0017),
    wash: hex(0xefefef),
    hover: hex(0xf6f6f6),
    wash_tint: hexa(0x0000_0012),
    hover_tint: hexa(0x0000_000a),
    card: hex(0xfafafa),
    segment_track: hex(0xefefef),
    segment_thumb: hex(0xffffff),
    shadow_raised: hexa(0x0000_001f),
    glass: hexa(0xffff_fff5),
    scrim: hexa(0x0000_0033),
    danger: hex(0xc62828),
    brand: hex(0x8f7f00),
    on_brand: hex(0xffffff),
    soundcloud: hex(0xff5500),
    shadow_floating: hexa(0x0000_0024),
    shadow_overlay: hexa(0x0000_004d),
    // Darker so a marker's flag holds 3:1 on white.
    markers: [
        0x8f7f00, 0xc96a00, 0xd12c2c, 0xc4308f, 0x7a45d6, 0x1f63d1, 0x0f8f8f, 0x1f9a45,
    ]
    .map(hex),
});

static LIGHT_ACTIVE: AtomicBool = AtomicBool::new(false);

/// The desktop's palette while the app wears it. The flag keeps every other theme off the lock.
static DESKTOP: RwLock<Option<Palette>> = RwLock::new(None);
static DESKTOP_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Switches every colour read after this call to `appearance`, in the desktop's palette if one is
/// given. Returns whether anything changed, so the caller refreshes the windows only then.
pub fn show(appearance: Appearance, desktop: Option<Palette>) -> bool {
    let light = appearance == Appearance::Light;
    let mut changed = LIGHT_ACTIVE.swap(light, Ordering::Relaxed) != light;
    if desktop.is_some() || DESKTOP_ACTIVE.load(Ordering::Relaxed) {
        let mut worn = DESKTOP.write().unwrap_or_else(PoisonError::into_inner);
        changed |= *worn != desktop;
        DESKTOP_ACTIVE.store(desktop.is_some(), Ordering::Relaxed);
        *worn = desktop;
    }
    changed
}

pub fn appearance() -> Appearance {
    if LIGHT_ACTIVE.load(Ordering::Relaxed) {
        Appearance::Light
    } else {
        Appearance::Dark
    }
}

fn read<T>(pick: impl FnOnce(&Palette) -> T) -> T {
    if DESKTOP_ACTIVE.load(Ordering::Relaxed) {
        let desktop = DESKTOP.read().unwrap_or_else(PoisonError::into_inner);
        if let Some(palette) = desktop.as_ref() {
            return pick(palette);
        }
    }
    pick(palette_for(appearance()))
}

/// Every colour at once; for one, call its function.
pub fn palette() -> Palette {
    read(|palette| *palette)
}

/// One of Playhead's own palettes whatever the app is showing, for previews of the other theme.
pub fn palette_for(appearance: Appearance) -> &'static Palette {
    match appearance {
        Appearance::Dark => &DARK,
        Appearance::Light => &LIGHT,
    }
}

pub fn frame() -> Hsla {
    read(|p| p.frame)
}
pub fn ground() -> Hsla {
    read(|p| p.ground)
}
pub fn ink() -> Hsla {
    read(|p| p.ink)
}
/// The played bars: `ink` by default, and for a cover without a color of its own.
pub fn waveform_ink(color: Option<WaveformColor>) -> Hsla {
    match color {
        Some(WaveformColor::Fixed(color)) => marker_color(Some(color)),
        Some(WaveformColor::Cover) => super::cover::ink().unwrap_or_else(ink),
        None => ink(),
    }
}

pub fn on_ink() -> Hsla {
    read(|p| p.on_ink)
}
pub fn muted() -> Hsla {
    read(|p| p.muted)
}
pub fn faint() -> Hsla {
    read(|p| p.faint)
}
pub fn line_strong() -> Hsla {
    read(|p| p.line_strong)
}
pub fn hairline() -> Hsla {
    read(|p| p.hairline)
}
pub fn wash() -> Hsla {
    read(|p| p.wash)
}
pub fn wash_tint() -> Hsla {
    read(|p| p.wash_tint)
}
pub fn hover_tint() -> Hsla {
    read(|p| p.hover_tint)
}
pub fn card() -> Hsla {
    read(|p| p.card)
}
pub fn segment_track() -> Hsla {
    read(|p| p.segment_track)
}
pub fn segment_thumb() -> Hsla {
    read(|p| p.segment_thumb)
}
pub fn shadow_floating() -> Hsla {
    read(|p| p.shadow_floating)
}
pub fn shadow_overlay() -> Hsla {
    read(|p| p.shadow_overlay)
}
pub fn shadow_raised() -> Hsla {
    read(|p| p.shadow_raised)
}
pub fn glass() -> Hsla {
    read(|p| p.glass)
}
pub fn scrim() -> Hsla {
    read(|p| p.scrim)
}
pub fn danger() -> Hsla {
    read(|p| p.danger)
}
pub fn brand() -> Hsla {
    read(|p| p.brand)
}
pub fn on_brand() -> Hsla {
    read(|p| p.on_brand)
}
pub fn soundcloud() -> Hsla {
    read(|p| p.soundcloud)
}

/// A marker the person coloured, as a flag over the waveform.
pub fn marker_color(color: Option<MarkerColor>) -> Hsla {
    let index = match color.unwrap_or_default() {
        MarkerColor::Yellow => 0,
        MarkerColor::Orange => 1,
        MarkerColor::Red => 2,
        MarkerColor::Pink => 3,
        MarkerColor::Purple => 4,
        MarkerColor::Blue => 5,
        MarkerColor::Cyan => 6,
        MarkerColor::Green => 7,
    };
    read(|p| p.markers[index])
}

/// `color` at `alpha` of its own opacity, for fades and scrims built on a token.
pub fn alpha(mut color: Hsla, alpha: f32) -> Hsla {
    color.a *= alpha;
    color
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_switches_the_palette() {
        show(Appearance::Light, None);
        assert_eq!(ink(), hex(0x171717));
        show(Appearance::Dark, None);
        assert_eq!(ink(), hex(0xededed));
    }
}
