//! Dragging track rows (`TrackList.tsx` `onDragStart`): the dragged ids are the selection when the
//! row is part of it, otherwise the row alone. Sidebar playlists and tags take the drop.

use gpui_kit::{
    div, prelude::*, px, Context, FontWeight, IntoElement, Pixels, Point, Render, SharedString,
    Styled, Window,
};

use crate::theme;
use crate::widgets::icon::{icon, Icon};

#[derive(Clone, Debug)]
pub struct DraggedTracks {
    pub ids: Vec<String>,
    /// The track's title for one track, else "N tracks".
    pub label: SharedString,
}

impl DraggedTracks {
    pub fn new(ids: Vec<String>, title: &str) -> Self {
        let label = match ids.len() {
            1 => SharedString::from(title.to_string()),
            count => SharedString::from(format!("{count} tracks")),
        };
        Self { ids, label }
    }
}

/// The small pill that follows the pointer while dragging.
pub struct DragPreview {
    label: SharedString,
    /// Where the row was grabbed; GPUI draws the preview that far up and left of the pointer.
    grab: Point<Pixels>,
}

impl DragPreview {
    pub fn new(dragged: &DraggedTracks, grab: Point<Pixels>) -> Self {
        Self {
            label: dragged.label.clone(),
            grab,
        }
    }
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let pill = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .max_w(px(260.0))
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(8.0))
            .bg(theme::popover_background())
            .border_1()
            .border_color(theme::border())
            .shadow_md()
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::foreground())
            .child(icon(Icon::ListMusic, 13.0, theme::text_secondary()))
            .child(div().min_w_0().truncate().child(self.label.clone()));
        div()
            .pl(self.grab.x + px(10.0))
            .pt(self.grab.y + px(10.0))
            .child(pill)
    }
}
