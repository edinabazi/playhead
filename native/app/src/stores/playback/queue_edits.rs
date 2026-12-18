//! The play queue's edits (`use-playback-queue.ts`): the panel toggle, playing an item,
//! reordering, adding and removing. The queue lives in the session settings.

use gpui_kit::Context;
use playhead_model::actions::{Change, Toast};
use playhead_model::list::DropEdge;
use playhead_model::queue;
use playhead_model::settings::PlaybackQueue;
use playhead_model::shell::ShellKey;

use super::PlaybackStore;

/// Where added tracks go: the row menu's Play Next and Play Later, or where they were dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueuePosition {
    Next,
    Later,
    /// Before or after a queue item, from a drag out of the track list.
    At(String, DropEdge),
}

impl PlaybackStore {
    fn edit_queue(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut PlaybackQueue, bool)) {
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| {
                let shuffle = shell.settings.session.shuffle_enabled;
                edit(&mut shell.settings.session.queue, shuffle);
            })
        });
    }

    pub fn toggle_queue_panel(&mut self, cx: &mut Context<Self>) {
        let mut next_open = false;
        self.edit_queue(cx, |queue, _| {
            queue.panel_open = !queue.panel_open;
            next_open = queue.panel_open;
        });
        crate::telemetry::track(
            &self.library,
            "queue_panel_toggled",
            crate::telemetry::props([("open", serde_json::Value::Bool(next_open))]),
            cx,
        );
    }

    /// Double-clicking a queue row plays it without rebuilding the queue.
    pub fn play_queue_item(&mut self, item_id: &str, cx: &mut Context<Self>) {
        let track_id = {
            let session = &self.shell(cx).settings.session;
            queue::visible_items(&session.queue, session.shuffle_enabled)
                .iter()
                .find(|item| item.id == item_id)
                .map(|item| item.track_id.clone())
        };
        let Some(track) = track_id.and_then(|id| self.lookup_track(&id, cx)) else {
            return;
        };
        let item_id = item_id.to_string();
        self.load(track, true, cx);
        self.edit_queue(cx, |queue, _| queue.active_item_id = Some(item_id));
    }

    pub fn reorder_queue(
        &mut self,
        item_ids: &[String],
        target: &str,
        edge: DropEdge,
        cx: &mut Context<Self>,
    ) {
        self.edit_queue(cx, |queue, shuffle| {
            queue::reorder(queue, item_ids, target, edge, shuffle)
        });
    }

    pub fn remove_from_queue(&mut self, item_id: &str, cx: &mut Context<Self>) {
        self.edit_queue(cx, |queue, _| queue::remove_item(queue, item_id));
    }

    /// Play Next goes after the playing item, Play Later at the end, a drop where it landed; all
    /// with Electron's toast.
    pub fn add_to_queue(
        &mut self,
        track_ids: &[String],
        position: QueuePosition,
        cx: &mut Context<Self>,
    ) {
        if track_ids.is_empty() {
            return;
        }
        let toast = if track_ids.len() == 1 {
            "Track added to queue.".to_string()
        } else {
            format!("{} tracks added to queue.", track_ids.len())
        };
        self.library.update(cx, |library, cx| {
            library.update(cx, |shell| {
                let shuffle = shell.settings.session.shuffle_enabled;
                let queue = &mut shell.settings.session.queue;
                let (target, edge) = match position {
                    QueuePosition::Next => (queue.active_item_id.clone(), DropEdge::After),
                    QueuePosition::Later => (None, DropEdge::After),
                    QueuePosition::At(item_id, edge) => (Some(item_id), edge),
                };
                queue::add_tracks(queue, track_ids, target.as_deref(), edge, shuffle);
                Change::keys(&[ShellKey::Settings]).with_toast(Toast::message(toast))
            })
        });
    }
}
