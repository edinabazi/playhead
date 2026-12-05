//! The Library health counts: duplicates, missing files, suspect lossless files and tracks
//! without analysis, worked out off the main thread and again whenever tracks change.

use std::path::Path;
use std::time::Duration;

use gpui_kit::{Context, Entity, Subscription, Task};
use playhead_core::library::TrackQuery;
use playhead_core::lossless_check::{self, Verdict};
use playhead_model::analysis::{self, CacheDirs};
use playhead_model::health::HealthCounts;
use playhead_model::records::{LibraryTrack, SourceType};

use super::analysis::BatchStatus;
use super::{AnalysisQueue, LibraryEvent, LibraryStore, SearchDb};

/// Launch is left alone for this long before the first count.
const STARTUP_DELAY: Duration = Duration::from_secs(4);
/// Changes arriving together (a scan, a batch of edits) are counted once they settle.
const SETTLE: Duration = Duration::from_secs(2);
/// Tracks read per lock of the database, so search stays responsive on large libraries.
const CHUNK: usize = 1000;

pub struct HealthStore {
    library: Entity<LibraryStore>,
    counts: HealthCounts,
    counting: bool,
    last_batch: BatchStatus,
    task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl HealthStore {
    pub fn new(
        library: Entity<LibraryStore>,
        analysis: Entity<AnalysisQueue>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![
            cx.subscribe(&library, |this, _, event, cx| {
                if matches!(event, LibraryEvent::TracksChanged) {
                    this.schedule(SETTLE, cx);
                }
            }),
            // A finished analysis batch changes what is left to analyse.
            cx.observe(&analysis, |this, analysis, cx| {
                let status = analysis.read(cx).batch().status;
                if status != this.last_batch {
                    this.last_batch = status;
                    if status == BatchStatus::Complete {
                        this.schedule(Duration::ZERO, cx);
                    }
                }
            }),
        ];
        let mut this = Self {
            library,
            counts: HealthCounts::default(),
            counting: false,
            last_batch: BatchStatus::Idle,
            task: None,
            _subscriptions: subscriptions,
        };
        this.schedule(STARTUP_DELAY, cx);
        this
    }

    pub fn counts(&self) -> HealthCounts {
        self.counts
    }

    pub fn counting(&self) -> bool {
        self.counting
    }

    /// Counts again now, as after one of the care dialogs closes.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.schedule(Duration::ZERO, cx);
    }

    /// Counts after `delay`; a newer call replaces a waiting one.
    fn schedule(&mut self, delay: Duration, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let db = library.search_db().clone();
        let paths = library.paths();
        let dirs = CacheDirs {
            waveforms: paths.waveforms(),
            bpm: paths.bpm(),
        };
        let library = self.library.clone();
        self.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            // A scan still running will change the tracks again; its end counts.
            if library.read_with(cx, |library, _| library.scanning()) {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                this.counting = true;
                cx.notify();
            });
            let counts = cx
                .background_executor()
                .spawn(async move { count(&db, &dirs) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.counting = false;
                match counts {
                    Ok(counts) => this.counts = counts,
                    Err(error) => log::warn!("counting library health failed: {error}"),
                }
                cx.notify();
            });
        }));
    }
}

/// One pass over the library: each track checked for its file, its analysis and, for a
/// lossless file, a lossless verdict already cached.
fn count(db: &SearchDb, dirs: &CacheDirs) -> playhead_model::Result<HealthCounts> {
    let duplicates = db.read(|store| store.duplicate_count())?;
    let query = TrackQuery {
        source_type: SourceType::LibraryTracks.as_str().to_string(),
        ..Default::default()
    };
    let ids = db.read(|store| store.query_track_ids(&query))?;
    let mut tally = Tally::default();
    for chunk in ids.chunks(CHUNK) {
        let tracks = db.read(|store| store.tracks_by_ids(chunk))?;
        for track in &tracks {
            tally.add(track, dirs, &dirs.bpm);
        }
    }
    Ok(HealthCounts {
        duplicates: Some(duplicates),
        missing: Some(tally.missing),
        suspect: Some(tally.suspect),
        unchecked: Some(tally.unchecked),
        unanalysed: Some(tally.unanalysed),
    })
}

#[derive(Default)]
struct Tally {
    missing: usize,
    suspect: usize,
    unchecked: usize,
    unanalysed: usize,
}

impl Tally {
    fn add(&mut self, track: &LibraryTrack, dirs: &CacheDirs, verdicts: &Path) {
        if track.is_remote() || track.is_soundcloud() {
            return;
        }
        if !Path::new(&track.path).exists() {
            self.missing += 1;
            return;
        }
        if analysis::missing(dirs, track) {
            self.unanalysed += 1;
        }
        if lossless_check::claims_lossless(&track.path, track.bit_rate) {
            match lossless_check::read_verdict(verdicts, &track.id, &track.path) {
                Some(Verdict::Lossy { .. } | Verdict::Upsampled { .. }) => self.suspect += 1,
                Some(_) => {}
                None => self.unchecked += 1,
            }
        }
    }
}
