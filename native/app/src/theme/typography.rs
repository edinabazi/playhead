//! The design system's type styles: Quo's Mac styles at Roomy. One family per platform (the
//! system font on the Mac, Inter elsewhere, see `fonts`); sizes, line heights and weights are
//! the same everywhere.
//!
//! Each style also carries its tracking, which differs by platform (Inter tracks tighter than
//! SF Pro). GPUI's text style has no letter spacing yet, so views cannot apply it; the values
//! stay here so the design system and the app agree once it does.

use gpui_kit::{px, FontWeight, Styled};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextStyle {
    /// Times, counts, keys, column heads, sidebar labels, shortcut hints.
    Caption,
    /// The line under a title: an artist, a setting's description, a page summary.
    Footnote,
    /// Rows, menus, buttons, setting titles. The default.
    Body,
    /// The playing track, the selected sidebar row, a button's word.
    BodyMedium,
    /// A section heading inside a page: a settings group, Up next.
    Callout,
    /// A page's name: the folder, the playlist, the settings pane.
    Title,
    /// Empty states and first run only.
    Display,
}

impl TextStyle {
    pub fn size(self) -> f32 {
        match self {
            Self::Caption => 12.5,
            Self::Footnote => 13.5,
            Self::Body | Self::BodyMedium => 14.5,
            Self::Callout => 16.5,
            Self::Title => 21.5,
            Self::Display => 29.5,
        }
    }

    pub fn line_height(self) -> f32 {
        match self {
            Self::Caption => 16.5,
            Self::Footnote => 17.5,
            Self::Body | Self::BodyMedium => 19.5,
            Self::Callout => 21.5,
            Self::Title => 25.5,
            Self::Display => 33.5,
        }
    }

    pub fn weight(self) -> FontWeight {
        match self {
            Self::Caption | Self::Footnote | Self::Body => FontWeight::NORMAL,
            Self::BodyMedium => FontWeight::MEDIUM,
            Self::Callout | Self::Title | Self::Display => FontWeight::SEMIBOLD,
        }
    }

    /// Letter spacing in em for this platform's family. Not applied yet (see the module note).
    #[allow(dead_code)]
    pub fn tracking_em(self) -> f32 {
        if cfg!(target_os = "macos") {
            match self {
                Self::Callout => -0.005,
                Self::Title => -0.01,
                Self::Display => -0.02,
                _ => 0.0,
            }
        } else {
            match self {
                Self::Caption => -0.005,
                Self::Footnote => -0.008,
                Self::Body | Self::BodyMedium => -0.01,
                Self::Callout => -0.014,
                Self::Title => -0.02,
                Self::Display => -0.025,
            }
        }
    }
}

/// `.text_style(TextStyle::Body)` on any styled element sets its size, line height and weight.
pub trait TypeStyled: Styled + Sized {
    fn text_style(self, style: TextStyle) -> Self {
        self.text_size(px(style.size()))
            .line_height(px(style.line_height()))
            .font_weight(style.weight())
    }
}

impl<E: Styled> TypeStyled for E {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_heights_match_the_design_system() {
        assert_eq!(TextStyle::Caption.line_height(), 16.5);
        assert_eq!(TextStyle::Body.line_height(), 19.5);
        assert_eq!(TextStyle::Display.line_height(), 33.5);
    }
}
