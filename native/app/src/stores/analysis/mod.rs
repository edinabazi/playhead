//! The background analysis queue (`App.tsx`'s BPM and key queue): tracks are decoded one at a
//! time for a missing BPM or key, and the results are saved together a moment later so a burst of
//! tracks writes the library once. "Analyze missing audio data" lives in `batch.rs`.

mod batch;

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use gpui_kit::{Context, Entity, Subscription, Task};
use playhead_model::analysis::{self, Analysed, CacheDirs, Wanted};
use playhead_model::records::LibraryTrack;
use playhead_model::track_list::TrackColumn;

pub use batch::{BatchProgress, BatchStatus};

use super::{LibraryStore, TrackListStore};

/// Electron flushes detected keys after two seconds; BPMs are saved with them here.
const SAVE_DELAY: Duration = Duration::from_millis(1000);
/// Electron works through this many tracks in view when the Key column is on.
const KEY_TRACKS_IN_VIEW: usize = 200;

pub struct AnalysisQueue {
    library: Entity<LibraryStore>,
    tracks: Entity<TrackListStore>,
    dirs: CacheDirs,
    jobs: VecDeque<(LibraryTrack, Wanted)>,
    queued: HashSet<String>,
    /// Tracks already tried for a key this session, so a track with no detectable key is not
    /// decoded again every time the list reloads.
    key_tried: HashSet<String>,
    worker: Option<Task<()>>,
    pending_bpm: Vec<(String, u32)>,
    pending_keys: Vec<(String, String)>,
    save: Option<Task<()>>,
    batch: BatchProgress,
    batch_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl AnalysisQueue {
    pub fn new(
        library: Entity<LibraryStore>,
        tracks: Entity<TrackListStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let paths = library.read(cx).paths();
        let dirs = CacheDirs {
            waveforms: paths.waveforms(),
            bpm: paths.bpm(),
        };
        // A reloaded list, or the Key column turned on, starts work on the tracks in view.
        let subscriptions = vec![
            cx.observe(&tracks, |this, _, cx| this.queue_keys_in_view(cx)),
            cx.observe(&library, |this, _, cx| this.queue_keys_in_view(cx)),
        ];
        let mut this = Self {
            library,
            tracks,
            dirs,
            jobs: VecDeque::new(),
            queued: HashSet::new(),
            key_tried: HashSet::new(),
            worker: None,
            pending_bpm: Vec::new(),
            pending_keys: Vec::new(),
            save: None,
            batch: BatchProgress::default(),
            batch_task: None,
            _subscriptions: subscriptions,
        };
        this.queue_keys_in_view(cx);
        this
    }

    /// With the Key column on, detects keys for the first tracks of the list.
    fn queue_keys_in_view(&mut self, cx: &mut Context<Self>) {
        let shell = self.library.read(cx).shell();
        let key_column = TrackColumn::Key.id();
        if !shell
            .settings
            .session
            .track_list
            .columns
            .iter()
            .any(|id| id == key_column)
        {
            return;
        }
        let missing: Vec<LibraryTrack> = self
            .tracks
            .read(cx)
            .first_tracks(KEY_TRACKS_IN_VIEW)
            .iter()
            .filter(|track| {
                !track.is_soundcloud()
                    && analysis::needs_key(shell, &track.id)
                    && !self.key_tried.contains(&track.id)
            })
            .cloned()
            .collect();
        for track in missing {
            self.key_tried.insert(track.id.clone());
            self.push(
                track,
                Wanted {
                    key: true,
                    ..Wanted::default()
                },
                cx,
            );
        }
    }

    fn push(&mut self, track: LibraryTrack, wanted: Wanted, cx: &mut Context<Self>) {
        if !self.queued.insert(track.id.clone()) {
            return;
        }
        self.jobs.push_back((track, wanted));
        if self.worker.is_none() {
            self.worker = Some(cx.spawn(async move |this, cx| loop {
                let next = this.update(cx, |this, _| {
                    let job = this.jobs.pop_front();
                    if job.is_none() {
                        this.worker = None;
                    }
                    job.map(|job| (job, this.dirs.clone()))
                });
                let Ok(Some(((track, wanted), dirs))) = next else {
                    return;
                };
                let id = track.id.clone();
                let result =
                    cx.background_executor()
                        .spawn(async move {
                            analysis::run(&dirs, &track, wanted, &AtomicBool::new(false))
                        })
                        .await;
                let _ = this.update(cx, |this, cx| {
                    this.queued.remove(&id);
                    match result {
                        Ok(analysed) => this.record(&id, analysed, cx),
                        Err(error) => log::warn!("could not analyse {id}: {error}"),
                    }
                });
            }));
        }
    }

    fn record(&mut self, track_id: &str, analysed: Analysed, cx: &mut Context<Self>) {
        if let Some(bpm) = analysed.bpm {
            self.pending_bpm.push((track_id.to_string(), bpm));
        }
        if let Some(key) = analysed.key {
            self.pending_keys.push((track_id.to_string(), key));
        }
        self.schedule_save(cx);
    }

    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        if self.save.is_some() || (self.pending_bpm.is_empty() && self.pending_keys.is_empty()) {
            return;
        }
        self.save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            let _ = this.update(cx, |this, cx| {
                this.save = None;
                this.flush(cx);
            });
        }));
    }

    /// Writes waiting BPMs and keys to the library.
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        let bpms = std::mem::take(&mut self.pending_bpm);
        let keys = std::mem::take(&mut self.pending_keys);
        if bpms.is_empty() && keys.is_empty() {
            return;
        }
        self.library
            .update(cx, |library, cx| library.apply_analysis(&bpms, keys, cx));
    }
}
