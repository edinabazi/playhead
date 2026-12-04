//! A track's cover (`TrackArtwork.tsx`): the cached image, or a music note on a light square.

use gpui_kit::{div, img, prelude::*, px, App, IntoElement, ObjectFit, RenderOnce, Styled, Window};
use playhead_model::records::LibraryTrack;

use super::icon::{icon, Icon};
use crate::theme;

/// A row's artwork corners, which a cover over it shares.
pub const SMALL_RADIUS: f32 = 6.0;
const SMALL_ICON: f32 = 18.0;

#[derive(IntoElement)]
pub struct Artwork {
    file: Option<String>,
    size: f32,
    radius: f32,
    icon_size: f32,
}

impl Artwork {
    pub fn sized(track: &LibraryTrack, size: f32, radius: f32, icon_size: f32) -> Self {
        Self {
            file: track.artwork_file(),
            size,
            radius,
            icon_size,
        }
    }

    /// The music-note square shown when nothing is loaded.
    pub fn empty(size: f32, radius: f32, icon_size: f32) -> Self {
        Self {
            file: None,
            size,
            radius,
            icon_size,
        }
    }

    /// The 40 px cover in track rows.
    pub fn small(track: &LibraryTrack) -> Self {
        Self {
            file: track.artwork_file(),
            size: theme::ART_ROW,
            radius: SMALL_RADIUS,
            icon_size: SMALL_ICON,
        }
    }
}

impl RenderOnce for Artwork {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let icon_size = self.icon_size;
        let fallback = move || icon(Icon::Music, icon_size, theme::muted()).into_any_element();
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(self.size))
            .rounded(px(self.radius))
            .overflow_hidden()
            .bg(theme::wash_tint())
            .map(|cell| match self.file {
                Some(file) => cell.child(
                    img(std::path::PathBuf::from(file))
                        .size_full()
                        // GPUI does not clip an image to its parent's radius.
                        .rounded(px(self.radius))
                        .object_fit(ObjectFit::Contain)
                        .with_fallback(fallback),
                ),
                None => cell.child(fallback()),
            })
    }
}
