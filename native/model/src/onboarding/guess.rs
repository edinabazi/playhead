//! A first guess at how someone listens, from the library they brought from 0.x, so the upgrade
//! flow can say why it picked what it picked.

use super::Listener;

/// What the guess reads from a library.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LibraryFacts {
    pub tracks: usize,
    /// Markers on a hot cue slot.
    pub hot_cues: usize,
    /// FLAC, WAV, AIFF, ALAC and DSD files.
    pub lossless: usize,
    pub folders: usize,
    pub duplicate_groups: usize,
}

/// Extensions counted as lossless, lower case.
pub const LOSSLESS: [&str; 8] = ["flac", "wav", "aif", "aiff", "alac", "dsf", "dff", "ape"];

/// The listener types the library suggests, most telling first. Never empty: a library that
/// says nothing in particular gets the casual listener.
pub fn guess(facts: LibraryFacts) -> Vec<Listener> {
    let mut picked = Vec::new();
    if facts.hot_cues >= 10 {
        picked.push(Listener::Dj);
    }
    if facts.tracks >= 50 && facts.lossless * 10 >= facts.tracks * 6 {
        picked.push(Listener::Audiophile);
    }
    if facts.folders >= 8 || (facts.tracks > 0 && facts.duplicate_groups * 20 >= facts.tracks) {
        picked.push(Listener::Collector);
    }
    if picked.is_empty() {
        picked.push(Listener::Casual);
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hot_cues_suggest_a_dj() {
        let facts = LibraryFacts { tracks: 500, hot_cues: 1260, ..Default::default() };
        assert_eq!(guess(facts), [Listener::Dj]);
    }

    #[test]
    fn a_mostly_lossless_library_suggests_an_audiophile() {
        let facts = LibraryFacts { tracks: 100, lossless: 70, ..Default::default() };
        assert_eq!(guess(facts), [Listener::Audiophile]);
    }

    #[test]
    fn many_folders_or_duplicates_suggest_a_collector() {
        let folders = LibraryFacts { tracks: 100, folders: 12, ..Default::default() };
        let duplicates = LibraryFacts { tracks: 100, duplicate_groups: 6, ..Default::default() };
        assert_eq!(guess(folders), [Listener::Collector]);
        assert_eq!(guess(duplicates), [Listener::Collector]);
    }

    #[test]
    fn a_library_that_says_nothing_gets_the_casual_listener() {
        let facts = LibraryFacts { tracks: 263, folders: 6, ..Default::default() };
        assert_eq!(guess(facts), [Listener::Casual]);
    }
}
