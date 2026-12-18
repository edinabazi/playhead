//! One search result: cover, title, subtitle and the kind on the right.

use gpui_kit::{div, px, AnyElement, IntoElement, ParentElement, Styled};
use playhead_model::search::SearchResult;

use crate::features::library::collection_art;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::artwork::Artwork;
use crate::widgets::Icon;

/// The kind column's widest: a track's folder name, or Artist and Album.
const KIND_WIDTH_TRACK: f32 = 170.0;
const KIND_WIDTH: f32 = 120.0;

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
                collection_art(&srcs, Icon::User, theme::ART_ROW, theme::RADIUS_SM)
                    .into_any_element(),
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
            collection_art(
                &single(&album.artwork_src),
                Icon::Music,
                theme::ART_ROW,
                theme::RADIUS_SM,
            )
            .into_any_element(),
            album.title.clone(),
            album.artist.clone(),
            "Album".into(),
        ),
    };
    let max_kind = if matches!(result, SearchResult::Track(_)) {
        KIND_WIDTH_TRACK
    } else {
        KIND_WIDTH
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
                    .text_style(TextStyle::Body)
                    .text_color(theme::ink())
                    .truncate()
                    .child(title),
            )
            .child(
                div()
                    .text_style(TextStyle::Footnote)
                    .text_color(theme::muted())
                    .truncate()
                    .child(subtitle),
            )
            .into_any_element(),
        div()
            .flex_none()
            .max_w(px(max_kind))
            .text_style(TextStyle::Caption)
            .text_color(theme::muted())
            .truncate()
            .child(kind)
            .into_any_element(),
    ]
}
