//! SoundCloud domain helpers: sidebar collection options, virtual collection IDs, and
//! waveform comment bucketing / active-comment lookup (`waveform-comments.ts`).

use std::collections::BTreeMap;

use playhead_core::soundcloud::SoundCloudComment;

/// Virtual SoundCloud collection IDs (matching `App.tsx` in 0.4).
pub const SEARCH_COLLECTION_ID: &str = "search";
pub const STATION_COLLECTION_ID: &str = "station";

/// A toggleable SoundCloud sidebar collection option (matching Settings › Integrations in 0.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollectionOption {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

pub const COLLECTION_OPTIONS: &[CollectionOption] = &[
    CollectionOption {
        id: "playlists",
        label: "Playlists",
        description: "Your SoundCloud playlists",
    },
    CollectionOption {
        id: "liked-tracks",
        label: "Loved Tracks",
        description: "Tracks you've liked on SoundCloud",
    },
    CollectionOption {
        id: "liked-playlists",
        label: "Liked Playlists",
        description: "Playlists you've liked on SoundCloud",
    },
    CollectionOption {
        id: "uploads",
        label: "Uploads",
        description: "Tracks you've uploaded to SoundCloud",
    },
    CollectionOption {
        id: "reposted-tracks",
        label: "Reposted Tracks",
        description: "Tracks you've reposted",
    },
    CollectionOption {
        id: "reposted-playlists",
        label: "Reposted Playlists",
        description: "Playlists you've reposted",
    },
    CollectionOption {
        id: "feed",
        label: "Following Feed",
        description: "Recent tracks from people you follow",
    },
];

/// A bucketed comment marker along the waveform (1:1 with `waveform-comments.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct CommentSlot {
    /// Horizontal position as a fraction of the track, `0.0..=1.0`.
    pub position: f32,
    /// Representative comment shown for the slot (newest one in the slot).
    pub comment: SoundCloudComment,
    /// How many comments fell into this slot.
    pub count: usize,
}

/// Groups comments into `slot_count` fixed-width buckets so the rendered marker count stays
/// bounded regardless of how many comments a track has.
pub fn bucket_comments(
    comments: &[SoundCloudComment],
    duration: f64,
    slot_count: usize,
) -> Vec<CommentSlot> {
    if duration <= 0.0 || slot_count == 0 {
        return Vec::new();
    }
    let mut slots: BTreeMap<usize, CommentSlot> = BTreeMap::new();
    for comment in comments {
        if comment.time < 0.0 || comment.time > duration {
            continue;
        }
        let index = (((comment.time / duration) * slot_count as f64).floor() as usize)
            .min(slot_count - 1);
        match slots.get_mut(&index) {
            Some(slot) => {
                slot.count += 1;
                let incoming = comment.created_at.as_deref().unwrap_or("");
                let existing = slot.comment.created_at.as_deref().unwrap_or("");
                if incoming > existing {
                    slot.comment = comment.clone();
                }
            }
            None => {
                slots.insert(
                    index,
                    CommentSlot {
                        position: ((index as f32) + 0.5) / slot_count as f32,
                        comment: comment.clone(),
                        count: 1,
                    },
                );
            }
        }
    }
    slots.into_values().collect()
}

/// Index of the comment to pop up at `time`: the last one at or before the playhead while it is
/// still within `hold_seconds`. `comments` must be sorted by `time`.
pub fn find_active_comment(
    comments: &[SoundCloudComment],
    time: f64,
    hold_seconds: f64,
) -> Option<usize> {
    if comments.is_empty() || time < 0.0 {
        return None;
    }
    let idx = comments.partition_point(|c| c.time <= time);
    if idx == 0 {
        return None;
    }
    let candidate = idx - 1;
    (time - comments[candidate].time < hold_seconds).then_some(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(id: &str, time: f64, created_at: &str) -> SoundCloudComment {
        SoundCloudComment {
            id: id.into(),
            body: format!("msg {id}"),
            time,
            created_at: Some(created_at.into()),
            username: "user".into(),
            avatar_url: None,
            user_url: None,
        }
    }

    #[test]
    fn buckets_comments_and_picks_newest() {
        let comments = vec![
            comment("1", 1.0, "2026-01-01"),
            comment("2", 2.0, "2026-01-05"),
            comment("3", 50.0, "2026-01-02"),
            comment("4", 150.0, "2026-01-03"), // beyond duration
        ];
        let slots = bucket_comments(&comments, 100.0, 10);
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0].count, 2);
        assert_eq!(slots[0].comment.id, "2");
        assert_eq!(slots[1].count, 1);
        assert_eq!(slots[1].comment.id, "3");
    }

    #[test]
    fn finds_active_comment_within_hold_window() {
        let comments = vec![
            comment("1", 10.0, ""),
            comment("2", 25.0, ""),
            comment("3", 26.0, ""),
        ];
        assert_eq!(find_active_comment(&comments, 9.9, 3.0), None);
        assert_eq!(find_active_comment(&comments, 10.0, 3.0), Some(0));
        assert_eq!(find_active_comment(&comments, 12.9, 3.0), Some(0));
        assert_eq!(find_active_comment(&comments, 13.0, 3.0), None);
        assert_eq!(find_active_comment(&comments, 26.5, 3.0), Some(2));
    }
}
