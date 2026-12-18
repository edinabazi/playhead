//! A second connection to the library database for work off the UI thread: search, so typing
//! never waits on SQLite over a large library, and the analysis batch's candidate scan. Electron
//! gets the same from running its queries in the main process, away from the renderer.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use playhead_model::search::{self, SearchRequest, SearchResult};
use playhead_model::store::Store;

#[derive(Clone)]
pub struct SearchDb {
    path: PathBuf,
    /// Opened on first use, on the thread that runs the first search.
    store: Arc<Mutex<Option<Store>>>,
}

impl SearchDb {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            store: Arc::default(),
        }
    }

    /// Runs a search, blocking: call it on a background thread.
    pub fn search(&self, request: &SearchRequest) -> playhead_model::Result<Vec<SearchResult>> {
        self.read(|store| search::execute(store, request))
    }

    /// Runs `read` on this connection, opening it first if needed. Blocking.
    pub fn read<T>(
        &self,
        read: impl FnOnce(&Store) -> playhead_model::Result<T>,
    ) -> playhead_model::Result<T> {
        let mut slot = self
            .store
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let store = match slot.take() {
            Some(store) => slot.insert(store),
            None => slot.insert(Store::open_with_cache(
                &self.path,
                super::library::PAGE_CACHE_KIB,
            )?),
        };
        read(store)
    }
}
