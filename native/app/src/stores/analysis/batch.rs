//! "Analyze missing audio data" (`analyzeMissingAudioData` in `App.tsx`): every local track
//! without a cached waveform, or without a BPM it should have, is decoded two at a time, with
//! progress for the Settings card and a toast at the end.

use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use futures::channel::mpsc::unbounded;
use futures::StreamExt;
use gpui_kit::Context;
use playhead_core::library::TrackQuery;
use playhead_model::actions::Tone;
use playhead_model::analysis::{self, Analysed, CacheDirs, Wanted};
use playhead_model::records::{LibraryTrack, SourceType};

use super::super::SearchDb;
use super::AnalysisQueue;

/// Scale native batch analysis workers to half the host cores (2..=4) to keep UI and playback smooth.
fn worker_count() -> usize {
    std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(2, 4))
        .unwrap_or(2)
}
/// Tracks read from SQLite at a time while looking for candidates.
const CHUNK: usize = 1000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BatchStatus {
    #[default]
    Idle,
    /// Looking for tracks that need work.
    Preparing,
    Running,
    Complete,
}

#[derive(Clone, Debug, Default)]
pub struct BatchProgress {
    pub status: BatchStatus,
    pub total: usize,
    pub completed: usize,
    pub failed: usize,
    pub current_title: String,
}

impl BatchProgress {
    pub fn busy(&self) -> bool {
        matches!(self.status, BatchStatus::Preparing | BatchStatus::Running)
    }

    /// Percent done, for the progress bar.
    pub fn percent(&self) -> f32 {
        match (self.total, self.status) {
            (0, BatchStatus::Complete) => 100.0,
            (0, _) => 0.0,
            (total, _) => (self.completed as f32 / total as f32 * 100.0).round(),
        }
    }
}

/// Local tracks that still need a waveform or a BPM. Releases the DB lock between chunks so
/// search and list prefetching remain responsive while scanning a 100k-track library.
fn candidates(db: &SearchDb, dirs: &CacheDirs) -> playhead_model::Result<Vec<LibraryTrack>> {
    let query = TrackQuery {
        source_type: SourceType::LibraryTracks.as_str().to_string(),
        ..Default::default()
    };
    let ids = db.read(|store| store.query_track_ids(&query))?;
    let mut found = Vec::new();
    for chunk in ids.chunks(CHUNK) {
        let tracks = db.read(|store| store.tracks_by_ids(chunk))?;
        found.extend(
            tracks
                .into_iter()
                .filter(|track| !track.is_soundcloud() && analysis::missing(dirs, track)),
        );
    }
    Ok(found)
}

fn finished_message(failed: usize) -> String {
    match failed {
        0 => "Audio analysis completed.".into(),
        1 => "Audio analysis completed with 1 failed track.".into(),
        n => format!("Audio analysis completed with {n} failed tracks."),
    }
}

impl AnalysisQueue {
    pub fn batch(&self) -> &BatchProgress {
        &self.batch
    }

    pub fn analyze_missing(&mut self, cx: &mut Context<Self>) {
        if self.batch.busy() {
            return self.toast("Audio analysis is already running.", Tone::Info, cx);
        }
        self.batch = BatchProgress {
            status: BatchStatus::Preparing,
            ..BatchProgress::default()
        };
        cx.notify();
        let db = self.library.read(cx).search_db().clone();
        let dirs = self.dirs.clone();
        self.batch_task = Some(cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn({
                    let dirs = dirs.clone();
                    async move { candidates(&db, &dirs) }
                })
                .await;
            let tracks = match found {
                Ok(tracks) => tracks,
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.batch = BatchProgress::default();
                        this.toast(format!("Audio analysis failed: {error}"), Tone::Error, cx);
                    });
                    return;
                }
            };
            let total = tracks.len();
            let _ = this.update(cx, |this, cx| {
                this.batch = BatchProgress {
                    status: if total == 0 {
                        BatchStatus::Complete
                    } else {
                        BatchStatus::Running
                    },
                    total,
                    current_title: tracks.first().map(|t| t.title.clone()).unwrap_or_default(),
                    ..BatchProgress::default()
                };
                if total == 0 {
                    this.toast("All tracks already have audio data.", Tone::Info, cx);
                }
                cx.notify();
            });
            if total == 0 {
                return;
            }

            let work = Arc::new(Mutex::new(VecDeque::from(tracks)));
            let (sender, mut results) = unbounded::<(LibraryTrack, Result<Analysed, String>)>();
            let workers: Vec<_> = (0..worker_count())
                .map(|_| {
                    let (work, sender, dirs) = (work.clone(), sender.clone(), dirs.clone());
                    cx.background_executor().spawn(async move {
                        let cancel = AtomicBool::new(false);
                        loop {
                            let next = work
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner())
                                .pop_front();
                            let Some(track) = next else { break };
                            let wanted = Wanted {
                                waveform: true,
                                bpm: analysis::needs_bpm(&track),
                                loudness: analysis::needs_loudness(&track),
                                ..Wanted::default()
                            };
                            // Electron counts a track whose tempo cannot be found as failed.
                            let result = analysis::run(&dirs, &track, wanted, &cancel).and_then(
                                |analysed| match analysed.bpm {
                                    None if wanted.bpm => Err("BPM could not be detected.".into()),
                                    _ => Ok(analysed),
                                },
                            );
                            if sender.unbounded_send((track, result)).is_err() {
                                break;
                            }
                        }
                    })
                })
                .collect();
            drop(sender);
            while let Some((track, result)) = results.next().await {
                let _ = this.update(cx, |this, cx| this.batch_step(track, result, cx));
            }
            drop(workers);
        }));
    }

    fn batch_step(
        &mut self,
        track: LibraryTrack,
        result: Result<Analysed, String>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(analysed) => self.record(&track.id, analysed, cx),
            Err(error) => {
                self.batch.failed += 1;
                log::warn!("could not analyse {}: {error}", track.path);
            }
        }
        self.batch.completed += 1;
        if self.batch.completed >= self.batch.total {
            self.batch.status = BatchStatus::Complete;
            self.batch.current_title.clear();
            self.flush(cx);
            self.toast(finished_message(self.batch.failed), Tone::Success, cx);
        } else {
            self.batch.current_title = track.title;
        }
        cx.notify();
    }

    fn toast(&self, text: impl Into<String>, tone: Tone, cx: &mut Context<Self>) {
        let text = text.into();
        self.library
            .update(cx, |library, cx| library.toast(text, tone, cx));
    }
}
