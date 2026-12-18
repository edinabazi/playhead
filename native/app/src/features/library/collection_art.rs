//! Artwork for an artist (up to four covers in a mosaic, `ArtistArtwork.tsx`) or an album.

use gpui_kit::{div, img, prelude::*, px, AnyElement, IntoElement, ObjectFit, Styled};
use playhead_model::ids;

use crate::theme;
use crate::widgets::icon::{icon, Icon};

/// The fallback icon: 20 px in the 48 px detail header, 18 px in a 40 px row.
const ROW_SIZE: f32 = 40.0;
const ICON_LARGE: f32 = 20.0;
const ICON: f32 = 18.0;

fn cover(src: &str) -> Option<AnyElement> {
    let file = ids::artwork_file(src)?;
    Some(
        img(std::path::PathBuf::from(file))
            .size_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
    )
}

/// `size` 40 with radius 12, or 48 with radius 14 in the detail header.
pub fn collection_art(srcs: &[String], fallback: Icon, size: f32, radius: f32) -> impl IntoElement {
    let covers: Vec<AnyElement> = srcs.iter().filter_map(|src| cover(src)).take(4).collect();
    let icon_size = if size > ROW_SIZE { ICON_LARGE } else { ICON };
    let frame = div()
        .flex()
        .flex_none()
        .size(px(size))
        .rounded(px(radius))
        .overflow_hidden()
        .bg(theme::wash());
    match covers.len() {
        0 => frame
            .items_center()
            .justify_center()
            .child(icon(fallback, icon_size, theme::muted())),
        // GPUI does not clip images to a parent's radius, so a single cover is rounded itself.
        1 => frame.children(
            srcs.iter()
                .filter_map(|src| ids::artwork_file(src))
                .take(1)
                .map(|file| {
                    img(std::path::PathBuf::from(file))
                        .size_full()
                        .rounded(px(radius))
                        .object_fit(ObjectFit::Cover)
                }),
        ),
        count => {
            let half = size / 2.0;
            // A 2×2 grid filled row by row; with two or three covers the first spans both rows.
            let (mut left, mut right) = (Vec::new(), Vec::new());
            for (index, cover) in covers.into_iter().enumerate() {
                let goes_left = if count == 4 {
                    index % 2 == 0
                } else {
                    index == 0
                };
                if goes_left {
                    left.push(cover)
                } else {
                    right.push(cover)
                }
            }
            let column = |items: Vec<AnyElement>| {
                div().w(px(half)).h_full().flex().flex_col().children(
                    items
                        .into_iter()
                        .map(|c| div().flex_1().w_full().overflow_hidden().child(c)),
                )
            };
            let (left, right) = (column(left), column(right));
            frame.flex().child(left).child(right)
        }
    }
}
