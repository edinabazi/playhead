//! What the upgrade flow reads from the library it found: the counts under "Came with you" and
//! the facts the listener guess is made from. Track paths and duplicates come off the database
//! on a background thread, so a 100k-track library doesn't stall the first frame.

use gpui_kit::{App, AsyncApp, Entity};
use playhead_model::onboarding::{LibraryFacts, LOSSLESS};

use crate::stores::LibraryStore;

#[derive(Clone, Debug, Default)]
pub struct CameWith {
    pub tracks: usize,
    pub folders: usize,
    pub playlists: usize,
    pub hot_cues: usize,
    pub favourites: usize,
}

/// The counts the shell already holds, without touching the database.
pub fn came_with(library: &Entity<LibraryStore>, cx: &App) -> CameWith {
    let library = library.read(cx);
    let shell = library.shell();
    CameWith {
        tracks: library.summary().track_count as usize,
        folders: shell.folders.len() + library.network_servers().len(),
        playlists: shell.playlists.len() + shell.smart_playlists.len(),
        hot_cues: hot_cues(library),
        favourites: shell.favorite_track_ids.len(),
    }
}

fn hot_cues(library: &LibraryStore) -> usize {
    library
        .shell()
        .track_markers
        .values()
        .flatten()
        .filter(|marker| marker.slot.is_some())
        .count()
}

/// Reads the facts for the guess in the background.
pub async fn read(library: Entity<LibraryStore>, cx: &mut AsyncApp) -> Option<LibraryFacts> {
    let (db, came) = library
        .read_with(cx, |store, cx| (store.search_db().clone(), came_with(&library, cx)));
    let (lossless, duplicate_groups) = cx
        .background_executor()
        .spawn(async move {
            let paths = db.read(|store| store.all_track_paths()).unwrap_or_default();
            let lossless = paths.iter().filter(|(_, path)| is_lossless(path)).count();
            let duplicates = db.read(|store| store.duplicate_count()).unwrap_or_default();
            (lossless, duplicates)
        })
        .await;
    Some(LibraryFacts {
        tracks: came.tracks,
        hot_cues: came.hot_cues,
        lossless,
        folders: came.folders,
        duplicate_groups,
    })
}

fn is_lossless(path: &str) -> bool {
    path.rsplit_once('.')
        .map(|(_, ext)| LOSSLESS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}
