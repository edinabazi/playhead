//! One search result: cover, title, subtitle and the kind on the right.

use gpui_kit::{div, px, AnyElement, FontWeight, IntoElement, ParentElement, Styled};
use playhead_model::search::SearchResult;

use crate::features::library::collection_art;
use crate::theme;
use crate::widgets::artwork::Artwork;
use crate::widgets::Icon;

fn single(src: &Option<String>) -> Vec<String> {
    src.iter().cloned().collect()
}

/// `folder` is the track's folder name in folder mode.
pub fn content(result: &SearchResult, folder: Option<String>) -> Vec<AnyElement> {
    let (cover, title, subtitle, kind): (AnyElement, String, String, String) = match result {
        SearchResult::Track(track) => (
            Artwork::small(track).into_any_element(),
            track.title.clone(),
            track.artist.clone(),
            folder.unwrap_or_else(|| "Track".into()),
        ),
        SearchResult::Artist(artist) => {
            let srcs = if artist.artwork_srcs.is_empty() {
                single(&artist.artwork_src)
            } else {
                artist.artwork_srcs.clone()
            };
            (
                collection_art(&srcs, Icon::User, 40.0, 12.0).into_any_element(),
                artist.name.clone(),
                format!(
                    "{} {}",
                    artist.track_count,
                    if artist.track_count == 1 {
                        "track"
                    } else {
                        "tracks"
                    }
                ),
                "Artist".into(),
            )
        }
        SearchResult::Album(album) => (
            collection_art(&single(&album.artwork_src), Icon::Music, 40.0, 12.0).into_any_element(),
            album.title.clone(),
            album.artist.clone(),
            "Album".into(),
        ),
    };
    let max_kind = if matches!(result, SearchResult::Track(_)) {
        170.0
    } else {
        120.0
    };
    vec![
        cover,
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(14.0 * 1.2))
                    .truncate()
                    .child(title),
            )
            .child(
                div()
                    .mt(px(4.0))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .line_height(px(13.0 * 1.2))
                    .text_color(theme::text_secondary())
                    .truncate()
                    .child(subtitle),
            )
            .into_any_element(),
        div()
            .flex_none()
            .max_w(px(max_kind))
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::text_tertiary())
            .truncate()
            .child(kind)
            .into_any_element(),
    ]
}
