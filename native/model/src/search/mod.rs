//! Ranking for the ⌘K search (`TrackSearchDialog.tsx`): exact, prefix, word-start and substring
//! matches, with weights per field so a title match beats an artist match.

mod query;

use crate::records::{LibraryTrack, SelectedSource, SourceType};
use crate::settings::LibraryMode;

pub use query::{execute, run, SearchRequest, SearchResult};

/// How many results the dialog shows.
pub const RESULT_LIMIT: usize = 24;
/// How many artists and albums are fetched to compete with the tracks.
pub const COLLECTION_LIMIT: u64 = 12;

pub fn normalize(value: &str) -> String {
    value.trim().to_lowercase()
}

/// Lower is better; `f64::INFINITY` means no match. `text` and `query` are normalized.
pub fn score_text(text: &str, query: &str) -> f64 {
    if text.is_empty() {
        return f64::INFINITY;
    }
    if text == query {
        return 0.0;
    }
    if text.starts_with(query) {
        return 1.0;
    }
    let bytes = text.as_bytes();
    let mut word_index = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b' ' {
            while index + 1 < bytes.len() && bytes[index + 1] == b' ' {
                index += 1;
            }
            word_index += 1;
            if text
                .get(index + 1..)
                .is_some_and(|rest| rest.starts_with(query))
            {
                return 2.0 + word_index as f64 / 10.0;
            }
        }
        index += 1;
    }
    match text.find(query) {
        // Electron counts UTF-16 units; characters are close enough for ordering.
        Some(byte) => 4.0 + text[..byte].chars().count() as f64 / 100.0,
        None => f64::INFINITY,
    }
}

/// The best score over `(normalized value, weight)` fields.
pub fn best_field_score(fields: &[(&str, f64)], query: &str) -> f64 {
    fields
        .iter()
        .map(|(value, weight)| score_text(value, query) + weight)
        .fold(f64::INFINITY, f64::min)
}

/// Keeps matches, best score first and then by label, up to `limit`.
pub fn rank<T>(mut scored: Vec<(T, String, f64)>, limit: usize) -> Vec<T> {
    scored.retain(|(_, _, score)| score.is_finite());
    scored.sort_by(|a, b| a.2.total_cmp(&b.2).then_with(|| a.1.cmp(&b.1)));
    scored
        .into_iter()
        .take(limit)
        .map(|(item, _, _)| item)
        .collect()
}

/// What the dialog searches; Tab moves to the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchMode {
    All,
    /// The open folder, playlist or other source.
    Scope,
    /// Remote SoundCloud track search.
    Soundcloud,
}

pub fn cycle(modes: &[SearchMode], current: SearchMode, step: isize) -> SearchMode {
    let Some(index) = modes.iter().position(|mode| *mode == current) else {
        return modes.first().copied().unwrap_or(current);
    };
    let len = modes.len() as isize;
    modes[(index as isize + step).rem_euclid(len) as usize]
}

/// Whether Tab can narrow the search to `kind` (`searchScope` in `App.tsx`): any source except
/// the library-wide lists, artist and album pages included.
pub fn can_scope(kind: SourceType) -> bool {
    !matches!(
        kind,
        SourceType::LibraryTracks
            | SourceType::LibraryArtists
            | SourceType::LibraryAlbums
            | SourceType::Soundcloud
    )
}

/// Where a track picked from the whole library is shown: all tracks in library mode, its
/// folder in folder mode (`playSearchResult`).
pub fn source_for_track(mode: LibraryMode, track: &LibraryTrack) -> SelectedSource {
    match mode {
        LibraryMode::Library => SelectedSource::new(SourceType::LibraryTracks, None),
        LibraryMode::Folder => {
            SelectedSource::new(SourceType::Folder, Some(track.folder_id.clone()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_follow_electron() {
        assert_eq!(score_text("abc", "abc"), 0.0);
        assert_eq!(score_text("abcdef", "abc"), 1.0);
        assert_eq!(score_text("the  abc", "abc"), 2.1);
        assert_eq!(score_text("one two abc", "abc"), 2.2);
        assert_eq!(score_text("xxabc", "abc"), 4.02);
        assert!(score_text("", "abc").is_infinite());
        assert!(score_text("xyz", "abc").is_infinite());
    }

    #[test]
    fn title_beats_artist_and_ties_sort_by_label() {
        let title = best_field_score(&[("burial", 0.0), ("someone", 3.0)], "burial");
        let artist = best_field_score(&[("archangel", 0.0), ("burial", 3.0)], "burial");
        assert!(title < artist);
        let ranked = rank(
            vec![
                ("b", "B".to_string(), 1.0),
                ("a", "A".to_string(), 1.0),
                ("x", "X".to_string(), f64::INFINITY),
                ("c", "C".to_string(), 0.0),
            ],
            10,
        );
        assert_eq!(ranked, vec!["c", "a", "b"]);
    }

    #[test]
    fn tab_cycles_modes_both_ways() {
        let modes = [SearchMode::All, SearchMode::Scope];
        assert_eq!(cycle(&modes, SearchMode::All, 1), SearchMode::Scope);
        assert_eq!(cycle(&modes, SearchMode::All, -1), SearchMode::Scope);
        assert_eq!(
            cycle(&[SearchMode::All], SearchMode::All, 1),
            SearchMode::All
        );
    }

    #[test]
    fn scope_skips_library_wide_lists() {
        assert!(can_scope(SourceType::Playlist));
        assert!(can_scope(SourceType::LibraryArtist));
        assert!(!can_scope(SourceType::LibraryTracks));
        assert!(!can_scope(SourceType::LibraryAlbums));
    }
}
