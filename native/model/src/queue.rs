//! The play queue, ported from `queue-model.ts`.

use std::collections::{HashMap, HashSet};

use crate::list::{move_before_or_after, DropEdge};
use crate::records::LibraryTrack;
use crate::settings::{PlaybackQueue, QueueItem, QueueSource};

/// A queue entry with a fresh v4 UUID, like Electron's `crypto.randomUUID()`. The bytes come
/// from the thread's seeded generator rather than the OS, so a 100k-track queue builds in
/// milliseconds; the ids only need to be unique, not unpredictable.
pub fn new_item(track_id: &str) -> QueueItem {
    let bytes = fastrand::u128(..).to_le_bytes();
    QueueItem {
        id: format!(
            "queue-{}",
            uuid::Builder::from_random_bytes(bytes).into_uuid()
        ),
        track_id: track_id.to_string(),
    }
}

/// Artist and album of each track, used to spread similar tracks apart when shuffling.
pub type ShuffleKeys = HashMap<String, (String, String)>;

pub fn shuffle_keys<'a>(tracks: impl IntoIterator<Item = &'a LibraryTrack>) -> ShuffleKeys {
    tracks
        .into_iter()
        .map(|track| {
            let key = shuffle_key(&track.artist, track.album.as_deref().unwrap_or(""));
            (track.id.clone(), key)
        })
        .collect()
}

/// The artist and album a shuffle compares, trimmed and lower-cased.
pub fn shuffle_key(artist: &str, album: &str) -> (String, String) {
    (artist.trim().to_lowercase(), album.trim().to_lowercase())
}

fn recent_penalty(candidate: &QueueItem, recent: &[QueueItem], keys: &ShuffleKeys) -> usize {
    let empty = (String::new(), String::new());
    let (artist, album) = keys.get(&candidate.track_id).unwrap_or(&empty);
    recent.iter().enumerate().fold(0, |penalty, (index, item)| {
        let (other_artist, other_album) = keys.get(&item.track_id).unwrap_or(&empty);
        let weight = recent.len() - index;
        let mut next = penalty;
        if !artist.is_empty() && artist == other_artist {
            next += 6 * weight;
        }
        if !album.is_empty() && album == other_album {
            next += 3 * weight;
        }
        next
    })
}

/// Shuffles while keeping the active item first and spacing out repeats of artist and album.
pub fn smart_shuffle(
    items: &[QueueItem],
    active_item_id: Option<&str>,
    keys: &ShuffleKeys,
) -> Vec<QueueItem> {
    if items.len() <= 2 {
        return items.to_vec();
    }
    let active = active_item_id
        .and_then(|id| items.iter().find(|item| item.id == id))
        .cloned();
    let mut remaining: Vec<QueueItem> = items
        .iter()
        .filter(|item| Some(&item.id) != active.as_ref().map(|a| &a.id))
        .cloned()
        .collect();
    fastrand::shuffle(&mut remaining);
    let mut next: Vec<QueueItem> = active.into_iter().collect();
    let window = ((items.len() as f64).sqrt().ceil() as usize).clamp(2, 4);
    // Candidates are taken from the end of the shuffled list, so removing one moves at most 64
    // items rather than the whole list (a 100k-track queue would otherwise take seconds).
    while !remaining.is_empty() {
        let recent = &next[next.len().saturating_sub(window)..];
        let last = remaining.len() - 1;
        let mut best = (last, usize::MAX);
        for (offset, candidate) in remaining.iter().rev().take(64).enumerate() {
            let score = recent_penalty(candidate, recent, keys);
            if score < best.1 {
                best = (last - offset, score);
            }
            if score == 0 {
                break;
            }
        }
        next.push(remaining.remove(best.0));
    }
    next
}

/// A queue containing all `track_ids` in order, with `active_track_id` marked active.
/// Keeping earlier tracks lets Repeat All wrap to the start of the list, lets Previous step
/// backward into earlier tracks, and includes the full list when shuffle is enabled.
pub fn build(
    track_ids: &[String],
    active_track_id: &str,
    source: Option<QueueSource>,
    keys: &ShuffleKeys,
    shuffle: bool,
) -> PlaybackQueue {
    let start = track_ids
        .iter()
        .position(|id| id == active_track_id)
        .unwrap_or(0);
    let items: Vec<QueueItem> = track_ids.iter().map(|id| new_item(id)).collect();
    let active_item_id = items.get(start).map(|item| item.id.clone());
    PlaybackQueue {
        shuffled_items: if shuffle {
            smart_shuffle(&items, active_item_id.as_deref(), keys)
        } else {
            Vec::new()
        },
        items,
        active_item_id,
        source,
        panel_open: false,
    }
}

pub fn visible_items(queue: &PlaybackQueue, shuffle: bool) -> &[QueueItem] {
    if shuffle && !queue.shuffled_items.is_empty() {
        &queue.shuffled_items
    } else {
        &queue.items
    }
}

pub fn active_index(queue: &PlaybackQueue, shuffle: bool) -> Option<usize> {
    let active = queue.active_item_id.as_deref()?;
    visible_items(queue, shuffle)
        .iter()
        .position(|item| item.id == active)
}

pub fn set_active_track(queue: &mut PlaybackQueue, track_id: &str) {
    let found = queue
        .items
        .iter()
        .chain(queue.shuffled_items.iter())
        .find(|item| item.track_id == track_id)
        .map(|item| item.id.clone());
    if let Some(id) = found {
        queue.active_item_id = Some(id);
    }
}

pub fn reorder(
    queue: &mut PlaybackQueue,
    item_ids: &[String],
    target: &str,
    edge: DropEdge,
    shuffle: bool,
) {
    let list = if shuffle {
        &mut queue.shuffled_items
    } else {
        &mut queue.items
    };
    let wanted: HashSet<&String> = item_ids.iter().collect();
    let moving: Vec<String> = list
        .iter()
        .filter(|item| wanted.contains(&item.id))
        .map(|item| item.id.clone())
        .collect();
    if moving.is_empty() || moving.iter().any(|id| id == target) {
        return;
    }
    let ids: Vec<String> = list.iter().map(|item| item.id.clone()).collect();
    let order = move_before_or_after(&ids, &moving, &target.to_string(), edge);
    let by_id: HashMap<String, QueueItem> =
        list.drain(..).map(|item| (item.id.clone(), item)).collect();
    *list = order
        .into_iter()
        .filter_map(|id| by_id.get(&id).cloned())
        .collect();
}

pub fn add_tracks(
    queue: &mut PlaybackQueue,
    track_ids: &[String],
    target: Option<&str>,
    edge: DropEdge,
    shuffle: bool,
) {
    let added: Vec<QueueItem> = track_ids.iter().map(|id| new_item(id)).collect();
    let Some(first) = added.first().map(|item| item.id.clone()) else {
        return;
    };
    let insert = |list: &mut Vec<QueueItem>| {
        let index = target
            .and_then(|target| list.iter().position(|item| item.id == target))
            .map(|index| {
                if edge == DropEdge::After {
                    index + 1
                } else {
                    index
                }
            })
            .unwrap_or(list.len());
        list.splice(index..index, added.iter().cloned());
    };
    if shuffle {
        queue.items.extend(added.iter().cloned());
        insert(&mut queue.shuffled_items);
    } else {
        insert(&mut queue.items);
    }
    if queue.active_item_id.is_none() {
        queue.active_item_id = Some(first);
    }
}

pub fn remove_item(queue: &mut PlaybackQueue, item_id: &str) {
    queue.items.retain(|item| item.id != item_id);
    queue.shuffled_items.retain(|item| item.id != item_id);
    if queue.active_item_id.as_deref() == Some(item_id) {
        queue.active_item_id = queue
            .items
            .first()
            .or(queue.shuffled_items.first())
            .map(|item| item.id.clone());
    }
}

/// Drops items whose tracks no longer exist.
pub fn prune(queue: &mut PlaybackQueue, valid_track_ids: &HashSet<String>) {
    queue
        .items
        .retain(|item| valid_track_ids.contains(&item.track_id));
    let kept: HashSet<String> = queue.items.iter().map(|item| item.id.clone()).collect();
    queue.shuffled_items.retain(|item| kept.contains(&item.id));
    if !queue
        .active_item_id
        .as_ref()
        .is_some_and(|id| kept.contains(id))
    {
        queue.active_item_id = queue.items.first().map(|item| item.id.clone());
    }
}

/// Turns shuffle on or off, building the shuffled order when it turns on.
pub fn set_shuffle(queue: &mut PlaybackQueue, shuffle: bool, keys: &ShuffleKeys) {
    queue.shuffled_items = if shuffle {
        smart_shuffle(&queue.items, queue.active_item_id.as_deref(), keys)
    } else {
        Vec::new()
    };
}

/// The queue panel's two sections (`QueuePanel.tsx`): the playing item, or the first one when
/// nothing in the queue is playing, and everything after it. Items whose tracks are gone are
/// left out by the caller before this.
pub fn now_and_next<'a>(
    items: &'a [QueueItem],
    active_item_id: Option<&str>,
) -> Option<(&'a QueueItem, &'a [QueueItem])> {
    let index = active_item_id
        .and_then(|active| items.iter().position(|item| item.id == active))
        .unwrap_or(0);
    let current = items.get(index)?;
    Some((current, &items[index + 1..]))
}

/// Which side of a row a drag over it drops on: the top half drops before it.
pub fn drop_edge(row_top: f32, row_height: f32, pointer_y: f32) -> DropEdge {
    if pointer_y < row_top + row_height / 2.0 {
        DropEdge::Before
    } else {
        DropEdge::After
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("t{i}")).collect()
    }

    #[test]
    fn build_keeps_full_list_and_marks_active_track() {
        let queue = build(&ids(5), "t2", None, &ShuffleKeys::new(), false);
        let tracks: Vec<_> = queue.items.iter().map(|i| i.track_id.as_str()).collect();
        assert_eq!(tracks, ["t0", "t1", "t2", "t3", "t4"]);
        assert_eq!(queue.active_item_id.as_ref(), Some(&queue.items[2].id));
        let (current, next) = now_and_next(&queue.items, queue.active_item_id.as_deref()).unwrap();
        assert_eq!(current.track_id, "t2");
        let upcoming: Vec<_> = next.iter().map(|i| i.track_id.as_str()).collect();
        assert_eq!(upcoming, ["t3", "t4"]);
    }

    #[test]
    fn shuffle_keeps_active_first_and_all_items() {
        let queue = build(&ids(20), "t0", None, &ShuffleKeys::new(), true);
        assert_eq!(queue.shuffled_items[0].id, queue.items[0].id);
        let mut a: Vec<_> = queue.shuffled_items.iter().map(|i| i.id.clone()).collect();
        let mut b: Vec<_> = queue.items.iter().map(|i| i.id.clone()).collect();
        a.sort();
        b.sort();
        assert_eq!(a, b);
    }

    #[test]
    fn shuffle_spreads_same_artist() {
        let tracks: Vec<LibraryTrack> = (0..12)
            .map(|i| LibraryTrack {
                id: format!("t{i}"),
                artist: if i < 3 { "A".into() } else { format!("B{i}") },
                ..Default::default()
            })
            .collect();
        let keys = shuffle_keys(&tracks);
        let items: Vec<QueueItem> = tracks.iter().map(|t| new_item(&t.id)).collect();
        fastrand::seed(7);
        let adjacent: usize = (0..20)
            .map(|_| {
                let shuffled = smart_shuffle(&items, None, &keys);
                shuffled
                    .windows(2)
                    .filter(|w| keys[&w[0].track_id].0 == "a" && keys[&w[1].track_id].0 == "a")
                    .count()
            })
            .sum();
        // A plain shuffle averages about 10 adjacent pairs over 20 runs here.
        assert!(adjacent < 7, "{adjacent} adjacent pairs");
    }

    #[test]
    fn add_remove_and_prune() {
        let mut queue = build(&ids(3), "t0", None, &ShuffleKeys::new(), false);
        let target = queue.items[0].id.clone();
        add_tracks(
            &mut queue,
            &["x".into()],
            Some(&target),
            DropEdge::After,
            false,
        );
        assert_eq!(queue.items[1].track_id, "x");
        let active = queue.active_item_id.clone().unwrap();
        remove_item(&mut queue, &active);
        assert_eq!(queue.active_item_id.as_ref(), Some(&queue.items[0].id));
        prune(&mut queue, &HashSet::from(["t2".to_string()]));
        assert_eq!(queue.items.len(), 1);
        assert_eq!(queue.active_item_id.as_ref(), Some(&queue.items[0].id));
    }

    #[test]
    fn reorder_moves_items() {
        let mut queue = build(&ids(4), "t0", None, &ShuffleKeys::new(), false);
        let first = queue.items[0].id.clone();
        let last = queue.items[3].id.clone();
        reorder(
            &mut queue,
            std::slice::from_ref(&first),
            &last,
            DropEdge::After,
            false,
        );
        assert_eq!(queue.items[3].id, first);
    }

    #[test]
    fn now_and_next_splits_on_the_active_item() {
        let items: Vec<QueueItem> = ["a", "b", "c"].iter().map(|id| new_item(id)).collect();
        let (current, next) = now_and_next(&items, Some(&items[1].id)).unwrap();
        assert_eq!(current.track_id, "b");
        assert_eq!(next.len(), 1);
        let (current, next) = now_and_next(&items, None).unwrap();
        assert_eq!(current.track_id, "a");
        assert_eq!(next.len(), 2);
        assert!(now_and_next(&[], None).is_none());
    }

    #[test]
    fn drop_edge_halves_the_row() {
        assert_eq!(drop_edge(100.0, 56.0, 120.0), DropEdge::Before);
        assert_eq!(drop_edge(100.0, 56.0, 140.0), DropEdge::After);
    }
}
