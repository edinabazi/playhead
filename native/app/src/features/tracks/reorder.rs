//! Reordering a playlist by dragging its rows (`TrackList.tsx` `canReorder`): the rows of an
//! unsorted playlist take dropped tracks, with a line on the half the pointer is over.

use gpui_kit::{App, Context, DragMoveEvent, Entity, Window};
use playhead_model::actions::reorder_in_playlist;
use playhead_model::list::DropEdge;
use playhead_model::queue;
use playhead_model::records::SourceType;

use super::drag::DraggedTracks;
use super::track_list::TrackList;

impl TrackList {
    /// The playlist whose rows can be dragged into a new order: none while the list is sorted.
    /// Returns `(is_soundcloud, playlist_or_collection_id)`.
    pub(super) fn reorderable_playlist(&self, cx: &App) -> Option<(bool, String)> {
        let shell = self.library.read(cx).shell();
        if shell.settings.session.track_list.sort.is_some() {
            return None;
        }
        let source = shell.selected_source.as_ref()?;
        match source.kind {
            SourceType::Playlist => source.id.clone().map(|id| (false, id)),
            SourceType::Soundcloud => source
                .id
                .clone()
                .filter(|id| id.starts_with("playlist:"))
                .map(|id| (true, id)),
            _ => None,
        }
    }

    /// `edge` is `None` once the pointer has left the row, which takes its line away.
    fn drag_tracks_over(&mut self, target: &str, edge: Option<DropEdge>, cx: &mut Context<Self>) {
        let Some(edge) = edge else {
            if self
                .drop_target
                .as_ref()
                .is_some_and(|(id, _)| id == target)
            {
                self.drop_target = None;
                cx.notify();
            }
            return;
        };
        let wanted = Some((target.to_string(), edge));
        if self.drop_target != wanted {
            self.drop_target = wanted;
            cx.notify();
        }
    }

    fn drop_tracks(&mut self, moving: &[String], target: &str, cx: &mut Context<Self>) {
        let edge = self
            .drop_target
            .take()
            .filter(|(id, _)| id == target)
            .map_or(DropEdge::Before, |(_, edge)| edge);
        cx.notify();
        let Some((is_soundcloud, playlist)) = self.reorderable_playlist(cx) else {
            return;
        };
        let (moving, target) = (moving.to_vec(), target.to_string());
        if is_soundcloud {
            let after = edge == DropEdge::After;
            self.integrations.update(cx, |int, cx| {
                int.reorder_soundcloud_playlist(playlist, moving, target, after, cx);
            });
            return;
        }
        self.library.update(cx, |library, cx| {
            library.update(cx, |shell| {
                reorder_in_playlist(shell, &playlist, &moving, &target, edge)
            })
        });
    }

    /// Forgets the line once a drag ends anywhere.
    pub(super) fn clear_drop_after_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.drop_target.is_some() && !cx.has_active_drag() {
            cx.defer_in(window, |this, _, cx| {
                this.drop_target = None;
                cx.notify();
            });
        }
    }
}

/// Follows dragged tracks over the row of `track_id`.
pub fn on_move(
    track_id: String,
    list: Entity<TrackList>,
) -> impl Fn(&DragMoveEvent<DraggedTracks>, &mut Window, &mut App) + 'static {
    move |event, _, cx| {
        let (bounds, pointer) = (event.bounds, event.event.position);
        let edge = bounds.contains(&pointer).then(|| {
            queue::drop_edge(
                f32::from(bounds.origin.y),
                f32::from(bounds.size.height),
                f32::from(pointer.y),
            )
        });
        list.update(cx, |list, cx| list.drag_tracks_over(&track_id, edge, cx));
    }
}

/// Moves the dropped tracks next to the row of `track_id`.
pub fn on_drop(
    track_id: String,
    list: Entity<TrackList>,
) -> impl Fn(&DraggedTracks, &mut Window, &mut App) + 'static {
    move |dragged, _, cx| {
        list.update(cx, |list, cx| list.drop_tracks(&dragged.ids, &track_id, cx));
    }
}
