//! Tracks of the selected source, paged in from SQLite as rows scroll into view, plus the row
//! selection. Mirrors `use-paged-library.ts`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui_kit::{Context, Entity, Subscription, Task};
use playhead_core::library::TrackQuery;
use playhead_model::records::LibraryTrack;
use playhead_model::source;

use super::library::{LibraryEvent, LibraryStore};

const PAGE_SIZE: usize = 200;
const MAX_CACHED_PAGES: usize = 8;

pub struct TrackListStore {
    library: Entity<LibraryStore>,
    query: Option<TrackQuery>,
    total: usize,
    total_duration: f64,
    pages: HashMap<usize, Vec<LibraryTrack>>,
    page_order: Vec<usize>,
    /// Every track id in order, for range selection and playback: read on a background thread
    /// after each reload, or on demand if it is needed before that finishes.
    all_ids: Option<Vec<String>>,
    load_ids: Option<Task<()>>,
    selected: Vec<String>,
    /// O(1) mirror of `selected` so rendering rows with large multi-selections stays instant.
    selected_set: HashSet<String>,
    selected_arc: Arc<[String]>,
    anchor: Option<usize>,
    _subscription: Subscription,
}

impl TrackListStore {
    pub fn new(library: Entity<LibraryStore>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.subscribe(&library, |this, _, event, cx| match event {
            LibraryEvent::SourceChanged => {
                this.set_selected(Vec::new());
                this.anchor = None;
                this.reload(cx);
            }
            LibraryEvent::TracksChanged | LibraryEvent::ListChanged => this.reload(cx),
            LibraryEvent::TrackMetadataUpdated(updated) => {
                this.patch_metadata(updated, cx);
            }
            LibraryEvent::Toast(_) => {}
        });
        let selected = library
            .read(cx)
            .shell()
            .settings
            .session
            .selected_track_ids
            .clone();
        let selected_set = selected.iter().cloned().collect();
        let selected_arc = Arc::from(selected.as_slice());
        let mut this = Self {
            library,
            query: None,
            total: 0,
            total_duration: 0.0,
            pages: HashMap::new(),
            page_order: Vec::new(),
            all_ids: None,
            load_ids: None,
            selected,
            selected_set,
            selected_arc,
            anchor: None,
            _subscription: subscription,
        };
        this.reload(cx);
        this
    }

    fn set_selected(&mut self, next: Vec<String>) {
        self.selected_set.clear();
        self.selected_set.extend(next.iter().cloned());
        self.selected_arc = Arc::from(next.as_slice());
        self.selected = next;
    }

    /// Patches cached pages in place when background analysis writes BPM or key, avoiding a full
    /// 100k-row reload every second unless the list is actively sorted by BPM or key.
    fn patch_metadata(&mut self, updated: &[LibraryTrack], cx: &mut Context<Self>) {
        let sorted_by_analysis = self.query.as_ref().is_some_and(|q| {
            matches!(q.sort_column.as_deref(), Some("bpm" | "key"))
        });
        if sorted_by_analysis {
            self.reload(cx);
            return;
        }
        if !updated.is_empty() {
            let by_id: HashMap<&str, &LibraryTrack> =
                updated.iter().map(|t| (t.id.as_str(), t)).collect();
            for page in self.pages.values_mut() {
                for track in page.iter_mut() {
                    if let Some(&replacement) = by_id.get(track.id.as_str()) {
                        *track = replacement.clone();
                    }
                }
            }
        }
        cx.notify();
    }

    /// Re-runs the query for the selected source and sort.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let shell = library.shell();
        let sort = shell.settings.session.track_list.sort.as_ref();
        self.query = shell.selected_source.as_ref().and_then(|source| {
            source::track_query(source, sort, shell.settings.library.show_subfolders)
        });
        self.pages.clear();
        self.page_order.clear();
        self.all_ids = None;
        self.load_ids = None;
        self.total = 0;
        self.total_duration = 0.0;
        if let Some(query) = &self.query {
            let first = TrackQuery {
                offset: Some(0),
                limit: Some(PAGE_SIZE as u64),
                ..query.clone()
            };
            match library.store().query_tracks(&first) {
                Ok(page) => {
                    self.total = page.total as usize;
                    self.total_duration = page.total_duration;
                    self.pages.insert(0, page.tracks);
                    self.page_order.push(0);
                }
                Err(error) => log::error!("track query failed: {error}"),
            }
        }
        self.prefetch_ids(cx);
        cx.notify();
    }

    /// Reads the list's ids off the UI thread so a double-click on a 100k list does not wait for
    /// them. A list that fits in the first page takes them from that page.
    fn prefetch_ids(&mut self, cx: &mut Context<Self>) {
        let Some(query) = self.query.clone() else {
            return;
        };
        if let Some(page) = self.pages.get(&0).filter(|page| page.len() >= self.total) {
            self.all_ids = Some(page.iter().map(|track| track.id.clone()).collect());
            return;
        }
        let db = self.library.read(cx).search_db().clone();
        let ids = cx
            .background_executor()
            .spawn(async move { db.read(|store| store.query_track_ids(&query)) });
        self.load_ids = Some(cx.spawn(async move |this, cx| {
            let ids = ids.await;
            let _ = this.update(cx, |this, _| match ids {
                Ok(ids) if this.all_ids.is_none() => this.all_ids = Some(ids),
                Ok(_) => {}
                Err(error) => log::warn!("could not read the list's track ids: {error}"),
            });
        }));
    }

    /// Up to `count` tracks from the top of the list, as far as they are loaded.
    pub fn first_tracks(&self, count: usize) -> &[LibraryTrack] {
        self.pages
            .get(&0)
            .map(|page| &page[..page.len().min(count)])
            .unwrap_or(&[])
    }

    pub fn len(&self) -> usize {
        self.total
    }

    /// Loads the pages that cover `range` so rows can be drawn.
    pub fn ensure_range(&mut self, range: std::ops::Range<usize>, cx: &mut Context<Self>) {
        let Some(query) = self.query.clone() else {
            return;
        };
        if range.is_empty() {
            return;
        }
        let first = range.start / PAGE_SIZE;
        let last = (range.end.saturating_sub(1)) / PAGE_SIZE;
        for page in first..=last {
            if self.pages.contains_key(&page) {
                continue;
            }
            let request = TrackQuery {
                offset: Some((page * PAGE_SIZE) as u64),
                limit: Some(PAGE_SIZE as u64),
                skip_count: Some(true),
                ..query.clone()
            };
            match self.library.read(cx).store().query_tracks(&request) {
                Ok(result) => {
                    self.pages.insert(page, result.tracks);
                    self.page_order.push(page);
                }
                Err(error) => log::error!("track page {page} failed: {error}"),
            }
        }
        while self.page_order.len() > MAX_CACHED_PAGES {
            let oldest = self.page_order.remove(0);
            if !(first..=last).contains(&oldest) {
                self.pages.remove(&oldest);
            } else {
                self.page_order.push(oldest);
                break;
            }
        }
    }

    pub fn track_at(&self, index: usize) -> Option<&LibraryTrack> {
        self.pages.get(&(index / PAGE_SIZE))?.get(index % PAGE_SIZE)
    }

    /// Track ids in list order (loaded once per query).
    pub fn all_ids(&mut self, cx: &mut Context<Self>) -> &[String] {
        if self.all_ids.is_none() {
            self.load_ids = None;
            let ids = match &self.query {
                Some(query) => self
                    .library
                    .read(cx)
                    .store()
                    .query_track_ids(query)
                    .unwrap_or_default(),
                None => Vec::new(),
            };
            log::debug!("read {} track ids on the UI thread", ids.len());
            self.all_ids = Some(ids);
        }
        self.all_ids.as_deref().unwrap_or(&[])
    }

    pub fn is_selected(&self, track_id: &str) -> bool {
        self.selected_set.contains(track_id)
    }

    pub fn selected(&self) -> &[String] {
        &self.selected
    }

    pub fn selected_arc(&self) -> Arc<[String]> {
        self.selected_arc.clone()
    }

    /// Click, ⌘-click and ⇧-click selection.
    pub fn click(
        &mut self,
        index: usize,
        track_id: &str,
        toggle: bool,
        extend: bool,
        cx: &mut Context<Self>,
    ) {
        if extend {
            let anchor = self.anchor.unwrap_or(index);
            let (start, end) = (anchor.min(index), anchor.max(index));
            let ids = self.all_ids(cx);
            let next = ids
                .get(start..=end.min(ids.len().saturating_sub(1)))
                .map(<[String]>::to_vec)
                .unwrap_or_default();
            self.set_selected(next);
        } else if toggle {
            let mut next = self.selected.clone();
            if self.selected_set.contains(track_id) {
                next.retain(|id| id != track_id);
            } else {
                next.push(track_id.to_string());
            }
            self.set_selected(next);
            self.anchor = Some(index);
        } else {
            self.set_selected(vec![track_id.to_string()]);
            self.anchor = Some(index);
        }
        self.save_selection(cx);
        cx.notify();
    }

    /// Selects just this track (when it starts playing); returns its row if it is in the list.
    pub fn select_only(&mut self, track_id: &str, cx: &mut Context<Self>) -> Option<usize> {
        let index = self.all_ids(cx).iter().position(|id| id == track_id);
        if self.selected.len() == 1 && self.selected[0] == track_id {
            return index;
        }
        self.set_selected(vec![track_id.to_string()]);
        self.anchor = index;
        self.save_selection(cx);
        cx.notify();
        index
    }

    fn save_selection(&self, cx: &mut Context<Self>) {
        let selected = self.selected.clone();
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| {
                shell.settings.session.selected_track_ids = selected
            });
        });
    }

    pub fn library(&self) -> &Entity<LibraryStore> {
        &self.library
    }
}
