//! The next few tracks in the queue, under the menu bar panel's player: cover, title and artist,
//! and a click plays that one.

use gpui_kit::{
    div, prelude::*, px, App, Entity, IntoElement, ParentElement, RenderOnce, Styled, Window,
};
use playhead_model::records::LibraryTrack;

use crate::stores::PlaybackStore;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::artwork::Artwork;

const ART: f32 = 32.0;

#[derive(IntoElement)]
pub struct UpNextRow {
    pub item_id: String,
    pub track: LibraryTrack,
    pub playback: Entity<PlaybackStore>,
}

impl RenderOnce for UpNextRow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (item_id, playback) = (self.item_id.clone(), self.playback);
        div()
            .id(gpui_kit::ElementId::Name(
                format!("pocket-next-{}", self.item_id).into(),
            ))
            .flex()
            .items_center()
            .gap(px(theme::SPACE_4))
            .px(px(theme::SPACE_3))
            .py(px(theme::SPACE_2 + 1.0))
            .mx(px(-theme::SPACE_3))
            .rounded(px(theme::RADIUS_SM))
            .cursor_pointer()
            .hover(|row| row.bg(theme::hover_tint()))
            .on_click(move |_, _, cx| {
                playback.update(cx, |playback, cx| playback.play_queue_item(&item_id, cx))
            })
            .child(Artwork::sized(&self.track, ART, theme::RADIUS_XS, 14.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_style(TextStyle::Footnote)
                            .text_color(theme::ink())
                            .child(self.track.display_title().to_string()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_style(TextStyle::Caption)
                            .text_color(theme::muted())
                            .child(self.track.display_artist().to_string()),
                    ),
            )
    }
}
