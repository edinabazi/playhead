//! Which track plays next, ported from `App.tsx`'s previous/next and on-end handlers.

use crate::queue;
use crate::settings::{PlaybackQueue, RepeatMode, SessionSettings};

/// Where the next track comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextTrack {
    /// Play this queue item.
    QueueItem { item_id: String, track_id: String },
    /// Play this track from the visible list.
    ListTrack(String),
    /// Restart the current track (repeat one).
    Restart,
    /// Nothing follows; stop.
    Stop,
}

/// Previous (-1) or next (+1) from the transport buttons: wraps around both ends.
pub fn step(
    queue: &PlaybackQueue,
    shuffle: bool,
    list: &[String],
    active_track_id: Option<&str>,
    selected_track_id: Option<&str>,
    direction: i32,
) -> NextTrack {
    let items = queue::visible_items(queue, shuffle);
    if !items.is_empty() {
        let current = queue::active_index(queue, shuffle).or_else(|| {
            active_track_id.and_then(|id| items.iter().position(|item| item.track_id == id))
        });
        let index = wrap(current, items.len(), direction);
        let item = &items[index];
        return NextTrack::QueueItem {
            item_id: item.id.clone(),
            track_id: item.track_id.clone(),
        };
    }
    if list.is_empty() {
        return NextTrack::Stop;
    }
    let current = active_track_id
        .and_then(|id| list.iter().position(|track| track == id))
        .or_else(|| selected_track_id.and_then(|id| list.iter().position(|track| track == id)));
    NextTrack::ListTrack(list[wrap(current, list.len(), direction)].clone())
}

fn wrap(current: Option<usize>, len: usize, direction: i32) -> usize {
    match current {
        None if direction < 0 => len - 1,
        None => 0,
        Some(index) => (index as i64 + direction as i64).rem_euclid(len as i64) as usize,
    }
}

/// What happens when a track plays to its end.
pub fn on_end(
    queue: &PlaybackQueue,
    shuffle: bool,
    repeat: RepeatMode,
    list: &[String],
    active_track_id: &str,
) -> NextTrack {
    if repeat == RepeatMode::One {
        return NextTrack::Restart;
    }
    let items = queue::visible_items(queue, shuffle);
    if !items.is_empty() {
        let next = match queue::active_index(queue, shuffle) {
            Some(index) => items.get(index + 1).or(if repeat == RepeatMode::All {
                items.first()
            } else {
                None
            }),
            None => items.first(),
        };
        return match next {
            Some(item) => NextTrack::QueueItem {
                item_id: item.id.clone(),
                track_id: item.track_id.clone(),
            },
            None => NextTrack::Stop,
        };
    }
    let next = list
        .iter()
        .position(|id| id == active_track_id)
        .and_then(|index| list.get(index + 1))
        .or(if repeat == RepeatMode::All {
            list.first()
        } else {
            None
        });
    match next {
        Some(id) => NextTrack::ListTrack(id.clone()),
        None => NextTrack::Stop,
    }
}

/// Align the queue with the track the audio callback just entered. A song can
/// occur more than once, so prefer the exact item selected by the playback order.
pub fn transitioned(session: &mut SessionSettings, id: &str) {
    let next = on_end(
        &session.queue,
        session.shuffle_enabled,
        session.repeat_mode,
        &[],
        session.active_track_id.as_deref().unwrap_or_default(),
    );
    match next {
        NextTrack::QueueItem { item_id, track_id } if track_id == id => {
            session.queue.active_item_id = Some(item_id);
        }
        NextTrack::Restart if session.active_track_id.as_deref() == Some(id) => {}
        _ => queue::set_active_track(&mut session.queue, id),
    }
    session.active_track_id = Some(id.to_owned());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::{build, ShuffleKeys};

    fn ids(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("t{i}")).collect()
    }

    #[test]
    fn gapless_transition_advances_past_duplicate_queue_entries() {
        let tracks = ["a".into(), "a".into(), "b".into()];
        let mut session = SessionSettings {
            queue: build(&tracks, "a", None, &ShuffleKeys::new(), false),
            active_track_id: Some("a".into()),
            ..Default::default()
        };
        transitioned(&mut session, "a");
        assert_eq!(queue::active_index(&session.queue, false), Some(1));
        session.repeat_mode = RepeatMode::One;
        transitioned(&mut session, "a");
        assert_eq!(queue::active_index(&session.queue, false), Some(1));
        session.repeat_mode = RepeatMode::Off;
        transitioned(&mut session, "b");
        assert_eq!(queue::active_index(&session.queue, false), Some(2));
    }

    #[test]
    fn step_wraps_in_queue() {
        let queue = build(&ids(3), "t0", None, &ShuffleKeys::new(), false);
        match step(&queue, false, &[], Some("t0"), None, -1) {
            NextTrack::QueueItem { track_id, .. } => assert_eq!(track_id, "t2"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn end_of_queue_stops_or_repeats() {
        let mut queue = build(&ids(2), "t0", None, &ShuffleKeys::new(), false);
        queue.active_item_id = Some(queue.items[1].id.clone());
        assert_eq!(
            on_end(&queue, false, RepeatMode::Off, &[], "t1"),
            NextTrack::Stop
        );
        assert!(
            matches!(on_end(&queue, false, RepeatMode::All, &[], "t1"), NextTrack::QueueItem { ref track_id, .. } if track_id == "t0")
        );
        assert_eq!(
            on_end(&queue, false, RepeatMode::One, &[], "t1"),
            NextTrack::Restart
        );
    }

    #[test]
    fn starting_on_last_track_wraps_to_first_with_repeat_all() {
        let queue = build(&ids(4), "t3", None, &ShuffleKeys::new(), false);
        assert!(
            matches!(on_end(&queue, false, RepeatMode::All, &[], "t3"), NextTrack::QueueItem { ref track_id, .. } if track_id == "t0")
        );
        assert_eq!(
            on_end(&queue, false, RepeatMode::Off, &[], "t3"),
            NextTrack::Stop
        );
    }

    #[test]
    fn list_fallback_without_queue() {
        let queue = PlaybackQueue::default();
        assert_eq!(
            on_end(&queue, false, RepeatMode::Off, &ids(3), "t1"),
            NextTrack::ListTrack("t2".into())
        );
        assert_eq!(
            step(&queue, false, &ids(3), None, None, 1),
            NextTrack::ListTrack("t0".into())
        );
    }
}
