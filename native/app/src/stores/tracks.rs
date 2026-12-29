//! Tracks of the selected source, paged in from SQLite as rows scroll into view, plus the row
//! selection. Mirrors `use-paged-library.ts`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui_kit::{Context, Entity, Subscription, Task};
use playhead_core::library::TrackQuery;
use playhead_model::harmonic::{HarmonicMatchMode, HarmonicTarget};
use playhead_model::records::{LibraryTrack, SourceType};
use playhead_model::settings::{SortDirection, TrackListSort};
use playhead_model::source;

use super::integrations::{IntegrationsEvent, IntegrationsStore};
use super::library::{LibraryEvent, LibraryStore};

const PAGE_SIZE: usize = 200;
const MAX_CACHED_PAGES: usize = 8;

pub struct TrackListStore {
    library: Entity<LibraryStore>,
    integrations: Entity<IntegrationsStore>,
    query: Option<TrackQuery>,
    /// Set when the active source is a SoundCloud collection.
    soundcloud_collection: Option<String>,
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
    harmonic_mode: HarmonicMatchMode,
    harmonic_target: Option<HarmonicTarget>,
    _subscriptions: [Subscription; 2],
}

impl TrackListStore {
    pub fn new(
        library: Entity<LibraryStore>,
        integrations: Entity<IntegrationsStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let lib_sub = cx.subscribe(&library, |this, _, event, cx| match event {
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
        let int_sub = cx.subscribe(&integrations, |this, _, event, cx| {
            if let IntegrationsEvent::SoundCloudTracksUpdated(cid) = event {
                if this.soundcloud_collection.as_deref() == Some(cid.as_str()) {
                    this.reload(cx);
                }
            }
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
            integrations,
            query: None,
            soundcloud_collection: None,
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
            harmonic_mode: HarmonicMatchMode::Off,
            harmonic_target: None,
            _subscriptions: [lib_sub, int_sub],
        };
        this.reload(cx);
        this
    }

    pub fn harmonic_mode(&self) -> HarmonicMatchMode {
        self.harmonic_mode
    }

    pub fn harmonic_target(&self) -> Option<&HarmonicTarget> {
        self.harmonic_target.as_ref()
    }

    pub fn cycle_harmonic_mode(&mut self, cx: &mut Context<Self>) {
        let prev = self.harmonic_mode;
        self.harmonic_mode = self.harmonic_mode.next();
        if prev == HarmonicMatchMode::Filter || self.harmonic_mode == HarmonicMatchMode::Filter {
            self.reload(cx);
        } else {
            cx.notify();
        }
    }

    pub fn set_harmonic_target(
        &mut self,
        target: Option<HarmonicTarget>,
        cx: &mut Context<Self>,
    ) {
        if self.harmonic_target == target {
            return;
        }
        self.harmonic_target = target;
        if self.harmonic_mode == HarmonicMatchMode::Filter {
            self.reload(cx);
        } else if self.harmonic_mode == HarmonicMatchMode::Highlight {
            cx.notify();
        }
    }

    pub fn is_loading(&self, cx: &gpui_kit::App) -> bool {
        self.soundcloud_collection
            .as_deref()
            .is_some_and(|cid| self.integrations.read(cx).is_loading_soundcloud_collection(cid))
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
        let (selected_source, sort) = {
            let library = self.library.read(cx);
            let shell = library.shell();
            (
                shell.selected_source.clone(),
                shell.settings.session.track_list.sort.clone(),
            )
        };
        self.pages.clear();
        self.page_order.clear();
        self.all_ids = None;
        self.load_ids = None;
        self.total = 0;
        self.total_duration = 0.0;
        self.soundcloud_collection = None;

        let filter_target = (self.harmonic_mode == HarmonicMatchMode::Filter)
            .then(|| self.harmonic_target.clone())
            .flatten();

        if let Some(src) = selected_source.as_ref().filter(|s| s.kind == SourceType::Soundcloud) {
            self.query = None;
            if let Some(cid) = src.id.clone() {
                self.soundcloud_collection = Some(cid.clone());
                self.integrations.update(cx, |store, cx| {
                    store.ensure_soundcloud_collection_loaded(&cid, false, cx);
                });
                if let Some(cached) = self.integrations.read(cx).soundcloud_tracks_for(&cid) {
                    let mut tracks = cached.to_vec();
                    if let Some(target) = filter_target.as_ref() {
                        let track_keys = &self.library.read(cx).shell().track_keys;
                        tracks.retain(|track| {
                            let key = track_keys.get(&track.id).map(String::as_str);
                            target.passes_filter(&track.id, track.bpm, key)
                        });
                    }
                    if let Some(sort) = sort.as_ref() {
                        sort_in_memory(&mut tracks, sort);
                    }
                    self.total = tracks.len();
                    self.total_duration = tracks.iter().map(|t| t.duration).sum();
                    self.all_ids = Some(tracks.iter().map(|t| t.id.clone()).collect());
                    for (page_idx, chunk) in tracks.chunks(PAGE_SIZE).enumerate() {
                        self.pages.insert(page_idx, chunk.to_vec());
                        self.page_order.push(page_idx);
                    }
                }
            }
            cx.notify();
            return;
        }

        self.query = selected_source
            .as_ref()
            .and_then(|source| source::track_query(source, sort.as_ref()))
            .map(|mut query| {
                if let Some(target) = filter_target.as_ref() {
                    query.match_keys = target.compatible_sql_keys();
                    query.match_bpm_ranges = target.compatible_bpm_ranges();
                    query.always_include_track_id = Some(target.track_id.clone());
                }
                query
            });
        if let Some(query) = &self.query {
            let first = TrackQuery {
                offset: Some(0),
                limit: Some(PAGE_SIZE as u64),
                ..query.clone()
            };
            match self.library.read(cx).store().query_tracks(&first) {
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

    /// Moves the single-row selection by `delta` rows (↑/↓ and ⇧↑/⇧↓), clamped to the list's
    /// bounds like a standard OS file list, and returns the newly selected row index.
    pub fn move_selection(
        &mut self,
        delta: isize,
        fallback_id: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let len = self.all_ids(cx).len();
        if len == 0 {
            return None;
        }
        let current = self
            .anchor
            .filter(|&idx| {
                idx < len
                    && self
                        .all_ids
                        .as_deref()
                        .and_then(|ids| ids.get(idx))
                        .is_some_and(|id| self.selected_set.contains(id))
            })
            .or_else(|| {
                let ids = self.all_ids.as_deref()?;
                self.selected
                    .first()
                    .and_then(|sel| ids.iter().position(|id| id == sel))
            })
            .or_else(|| {
                let ids = self.all_ids.as_deref()?;
                fallback_id.and_then(|active| ids.iter().position(|id| id == active))
            });
        let next = match current {
            Some(index) => (index as isize + delta).clamp(0, (len - 1) as isize) as usize,
            None if delta < 0 => len - 1,
            None => 0,
        };
        let next_id = self.all_ids.as_deref()?.get(next)?.clone();
        self.set_selected(vec![next_id]);
        self.anchor = Some(next);
        self.save_selection(cx);
        cx.notify();
        Some(next)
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

    pub fn integrations(&self) -> &Entity<IntegrationsStore> {
        &self.integrations
    }
}

#[test]
fn file_created_sort() {
    let mut tracks = [None, Some(1002), Some(1001)].map(|file_created_at| LibraryTrack {
        file_created_at,
        ..Default::default()
    });
    let mut sort = TrackListSort {
        column: "fileCreatedAt".into(),
        direction: SortDirection::Asc,
    };
    sort_in_memory(&mut tracks, &sort);
    assert_eq!(
        tracks.each_ref().map(|t| t.file_created_at),
        [Some(1001), Some(1002), None]
    );
    sort.direction = SortDirection::Desc;
    sort_in_memory(&mut tracks, &sort);
    assert_eq!(
        tracks.each_ref().map(|t| t.file_created_at),
        [Some(1002), Some(1001), None]
    );
}

fn sort_in_memory(tracks: &mut [LibraryTrack], sort: &TrackListSort) {
    tracks.sort_by(|a, b| {
        let ord = match sort.column.as_str() {
            "title" => a
                .display_title()
                .to_lowercase()
                .cmp(&b.display_title().to_lowercase()),
            "artist" => a
                .display_artist()
                .to_lowercase()
                .cmp(&b.display_artist().to_lowercase()),
            "fileCreatedAt" => match (a.file_created_at, b.file_created_at) {
                (Some(a), Some(b)) => a.cmp(&b),
                (a, b) => return a.is_none().cmp(&b.is_none()),
            },
            "duration" => a
                .duration
                .partial_cmp(&b.duration)
                .unwrap_or(std::cmp::Ordering::Equal),
            _ => std::cmp::Ordering::Equal,
        };
        match sort.direction {
            SortDirection::Asc => ord,
            SortDirection::Desc => ord.reverse(),
        }
    });
}
