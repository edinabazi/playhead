//! The card above an artist's or album's tracks (`LibraryDetailHeader.tsx`) with a back button.

use gpui_kit::{div, prelude::*, px, App, FontWeight, IntoElement, ParentElement, Styled};
use playhead_model::records::{SelectedSource, SourceType};

use super::collection_art::collection_art;
use crate::stores::LibraryStore;
use crate::theme;
use crate::widgets::icon::{icon, Icon};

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
                collection_art(&srcs, Icon::User, 48.0, 14.0).into_any_element(),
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
                collection_art(&srcs, Icon::Music, 48.0, 14.0).into_any_element(),
            )
        }
        _ => return None,
    };
    let library = library.clone();
    Some(
        div()
            .flex()
            .flex_none()
            .mr(px(8.0))
            .mb(px(10.0))
            .items_center()
            .gap(px(12.0))
            .rounded(px(16.0))
            .border_1()
            .border_color(theme::white(0.10))
            .bg(theme::white(0.035))
            .px(px(10.0))
            .py(px(7.0))
            .child(
                div()
                    .id("detail-back")
                    .flex()
                    .flex_none()
                    .size(px(24.0))
                    .mr(px(-8.0))
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::white(0.10)))
                    .child(icon(Icon::ChevronLeft, 14.0, theme::text_secondary()))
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
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .line_height(px(16.0))
                            .text_color(theme::text_secondary())
                            .child(kind),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(px(24.0))
                            .child(title),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .line_height(px(16.0))
                            .text_color(theme::text_secondary())
                            .child(subtitle),
                    ),
            ),
    )
}

fn tracks(count: u64) -> String {
    format!("{count} {}", if count == 1 { "track" } else { "tracks" })
}
