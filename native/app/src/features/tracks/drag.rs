//! Dragging track rows (`TrackList.tsx` `onDragStart`): the dragged ids are the selection when the
//! row is part of it, otherwise the row alone. Sidebar playlists and tags take the drop.

use std::sync::Arc;

use gpui_kit::SharedString;

#[derive(Clone, Debug)]
pub struct DraggedTracks {
    pub ids: Arc<[String]>,
    /// The track's title for one track, else "N tracks".
    pub label: SharedString,
}

impl DraggedTracks {
    pub fn new(ids: Arc<[String]>, title: &str) -> Self {
        let label = match ids.len() {
            1 => SharedString::from(title.to_string()),
            count => SharedString::from(format!("{count} tracks")),
        };
        Self { ids, label }
    }
}
