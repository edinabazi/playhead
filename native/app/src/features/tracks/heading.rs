//! The page's heading: the source's name as a title and a footnote summary under it. Artists'
//! and albums' pages open with their own (`library::detail_header`).

use gpui_kit::{div, px, IntoElement, ParentElement, Styled};
use playhead_model::format;
use playhead_model::records::SourceType;
use playhead_model::shell::LibraryShell;
use playhead_model::source;

use crate::theme::{self, TextStyle, TypeStyled};

pub fn page_heading(shell: &LibraryShell, count: usize) -> Option<impl IntoElement> {
    let selected = shell.selected_source.as_ref()?;
    if matches!(
        selected.kind,
        SourceType::LibraryArtist | SourceType::LibraryAlbum
    ) {
        return None;
    }
    let summary = format::count(count as u64, "track", "tracks");
    Some(
        div()
            .flex()
            .flex_col()
            .flex_none()
            .pb(px(theme::SPACE_6))
            .child(
                div()
                    .truncate()
                    .text_style(TextStyle::Title)
                    .text_color(theme::ink())
                    .child(source::title(shell, selected)),
            )
            .child(
                div()
                    .text_style(TextStyle::Footnote)
                    .text_color(theme::muted())
                    .child(summary),
            ),
    )
}
