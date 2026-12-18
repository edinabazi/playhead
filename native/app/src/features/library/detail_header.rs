//! The heading of an artist's or album's page: a back button, the artwork, and the name as a
//! title between its kind and a footnote summary. Unboxed, like every page heading.

use gpui_kit::{div, prelude::*, px, App, IntoElement, ParentElement, Styled};
use playhead_model::records::{SelectedSource, SourceType};

use super::collection_art::collection_art;
use crate::stores::LibraryStore;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};

/// The back button's chevron, and how far its stroke sits inside the icon's box (Lucide draws
/// it from 9 to 15 of 24). The button reaches out past the column by both, so the stroke sits
/// on the column's edge.
const BACK_ICON: f32 = 16.0;
const BACK_STROKE_INSET: f32 = BACK_ICON * 9.0 / 24.0;
const BACK_BLEED: f32 = (theme::ICON_BUTTON - BACK_ICON) / 2.0 + BACK_STROKE_INSET;

pub fn detail_header(
    library: &gpui_kit::Entity<LibraryStore>,
    cx: &App,
) -> Option<impl IntoElement> {
    let store = library.read(cx);
    let source = store.shell().selected_source.clone()?;
    let id = source.id.clone()?;
    let (back, kind, title, subtitle, art) = match source.kind {
        SourceType::LibraryArtist => {
            let artist = store
                .store()
                .artists(None, 0, u32::MAX as u64)
                .ok()?
                .items
                .into_iter()
                .find(|a| a.id == id)?;
            let count = artist.track_count;
            let srcs = if artist.artwork_srcs.is_empty() {
                artist.artwork_src.iter().cloned().collect()
            } else {
                artist.artwork_srcs
            };
            (
                SourceType::LibraryArtists,
                "Artist",
                artist.name,
                tracks(count),
                collection_art(&srcs, Icon::User, theme::ART_PLAYER, theme::RADIUS_SM)
                    .into_any_element(),
            )
        }
        SourceType::LibraryAlbum => {
            let album = store
                .store()
                .albums(None, 0, u32::MAX as u64)
                .ok()?
                .items
                .into_iter()
                .find(|a| a.id == id)?;
            let subtitle = [album.artist.clone(), tracks(album.track_count)]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            let srcs: Vec<String> = album.artwork_src.iter().cloned().collect();
            (
                SourceType::LibraryAlbums,
                "Album",
                album.title,
                subtitle,
                collection_art(&srcs, Icon::Music, theme::ART_PLAYER, theme::RADIUS_SM)
                    .into_any_element(),
            )
        }
        _ => return None,
    };
    let library = library.clone();
    Some(
        div()
            .flex()
            .flex_none()
            .pb(px(theme::SPACE_6))
            .items_center()
            .gap(px(theme::SPACE_5))
            .child(
                div()
                    .id("detail-back")
                    .flex()
                    .flex_none()
                    .size(px(theme::ICON_BUTTON))
                    .ml(px(-BACK_BLEED))
                    .mr(px(-theme::SPACE_2))
                    .items_center()
                    .justify_center()
                    .rounded(px(theme::RADIUS_FULL))
                    .hover(|s| s.bg(theme::hover_tint()))
                    .child(icon(Icon::ChevronLeft, BACK_ICON, theme::muted()))
                    .on_click(move |_, _, cx| {
                        library.update(cx, |library, cx| {
                            library.select(SelectedSource::new(back, None), cx)
                        })
                    }),
            )
            .child(art)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .text_style(TextStyle::Caption)
                            .text_color(theme::muted())
                            .child(kind),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_style(TextStyle::Title)
                            .text_color(theme::ink())
                            .child(title),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_style(TextStyle::Footnote)
                            .text_color(theme::muted())
                            .child(subtitle),
                    ),
            ),
    )
}

fn tracks(count: u64) -> String {
    format!("{count} {}", if count == 1 { "track" } else { "tracks" })
}
