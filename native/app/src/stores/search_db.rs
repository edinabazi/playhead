//! A second connection to the library database, used only by search, so a search over a large
//! library runs on a background thread and typing never waits on SQLite. Electron gets the same
//! from running its queries in the main process, away from the renderer.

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
        let mut slot = self
            .store
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if slot.is_none() {
            *slot = Some(Store::open(&self.path)?);
        }
        match slot.as_ref() {
            Some(store) => search::execute(store, request),
            None => Ok(Vec::new()),
        }
    }
}
