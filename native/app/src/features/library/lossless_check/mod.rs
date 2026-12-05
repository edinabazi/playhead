//! The Lossless check dialog: every local file that claims to be lossless is checked for the
//! hole a lossy encoder leaves at the top of the spectrum, and the suspects are listed. Checks
//! run in the background a few files at a time, are cached per file, and stop when the dialog
//! closes.

mod view;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use gpui_kit::{Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, Task, Window};
use playhead_core::library::TrackQuery;
use playhead_core::lossless_check::Verdict;
use playhead_model::records::LibraryTrack;

use super::lossless;
use crate::stores::{LibraryStore, PlaybackStore};

/// Files checked side by side, and per batch.
const WORKERS: usize = 4;
const BATCH: usize = WORKERS * 4;

pub struct LosslessCheckDialog {
    playback: Entity<PlaybackStore>,
    total: usize,
    checked: usize,
    unreadable: usize,
    suspects: Vec<(LibraryTrack, Verdict)>,
    scanning: bool,
    cancel: Arc<AtomicBool>,
    focus: FocusHandle,
    _task: Option<Task<()>>,
}

impl EventEmitter<DismissEvent> for LosslessCheckDialog {}

impl Focusable for LosslessCheckDialog {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Drop for LosslessCheckDialog {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn check_batch(
    directory: PathBuf,
    batch: Vec<LibraryTrack>,
    cancel: Arc<AtomicBool>,
) -> Vec<(LibraryTrack, Result<Verdict, String>)> {
    let size = batch.len().div_ceil(WORKERS).max(1);
    std::thread::scope(|scope| {
        let workers: Vec<_> = batch
            .chunks(size)
            .map(|part| {
                let (directory, cancel) = (&directory, &cancel);
                scope.spawn(move || {
                    part.iter()
                        .map(|track| {
                            (
                                track.clone(),
                                lossless::verdict_for(directory, track, cancel),
                            )
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap_or_default())
            .collect()
    })
}

impl LosslessCheckDialog {
    pub fn new(
        library: &Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let all = TrackQuery {
            source_type: "library-tracks".into(),
            limit: Some(100_000),
            skip_count: Some(true),
            ..TrackQuery::default()
        };
        let store = library.read(cx);
        let tracks: Vec<LibraryTrack> = store
            .store()
            .query_tracks(&all)
            .map(|page| page.tracks)
            .unwrap_or_else(|error| {
                log::warn!("listing tracks for the lossless check failed: {error}");
                Vec::new()
            })
            .into_iter()
            .filter(lossless::worth_checking)
            .collect();
        let directory = store.paths().bpm();
        let mut this = Self {
            playback,
            total: tracks.len(),
            checked: 0,
            unreadable: 0,
            suspects: Vec::new(),
            scanning: true,
            cancel: Arc::new(AtomicBool::new(false)),
            focus,
            _task: None,
        };
        this.start(directory, tracks, cx);
        this
    }

    fn start(&mut self, directory: PathBuf, tracks: Vec<LibraryTrack>, cx: &mut Context<Self>) {
        let cancel = self.cancel.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            for batch in tracks.chunks(BATCH) {
                let (directory, batch, worker_cancel) =
                    (directory.clone(), batch.to_vec(), cancel.clone());
                let results = cx
                    .background_executor()
                    .spawn(async move { check_batch(directory, batch, worker_cancel) })
                    .await;
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                let kept = this.update(cx, |this, cx| {
                    this.take(results);
                    cx.notify();
                });
                if kept.is_err() {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.scanning = false;
                cx.notify();
            });
        }));
    }

    fn take(&mut self, results: Vec<(LibraryTrack, Result<Verdict, String>)>) {
        for (track, verdict) in results {
            self.checked += 1;
            match verdict {
                Ok(verdict) if lossless::suspect(verdict) => self.suspects.push((track, verdict)),
                Ok(_) => {}
                Err(_) => self.unreadable += 1,
            }
        }
        // Most suspicious first: the lowest cutoff.
        self.suspects
            .sort_by(|(_, a), (_, b)| cutoff(*a).total_cmp(&cutoff(*b)));
    }
}

fn cutoff(verdict: Verdict) -> f64 {
    match verdict {
        Verdict::Lossy { cutoff_hz } | Verdict::Upsampled { cutoff_hz } => cutoff_hz,
        Verdict::Genuine | Verdict::Unknown => f64::MAX,
    }
}
