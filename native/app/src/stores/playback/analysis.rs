//! What the player learns from decoding the loaded track: the waveform, a BPM the track still
//! needs, and its loudness when volume normalisation is on. Electron does the BPM in the same
//! decode as the waveform and measures loudness in its normalisation queue.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use futures::FutureExt;
use gpui_kit::{Context, Task};
use playhead_model::analysis::{self, Analysed, CacheDirs, Wanted};
use playhead_model::audio::normalization;
use playhead_model::records::LibraryTrack;
use playhead_model::waveform::Waveform;

use super::PlaybackStore;

/// Exactly one speculative waveform. Dropping the task alone cannot interrupt a
/// synchronous decode already running on a worker, so also signal cancellation.
pub(super) struct UpcomingWaveform {
    id: String,
    path: String,
    modified: Option<f64>,
    size: Option<f64>,
    cancel: Arc<AtomicBool>,
    task: Task<Option<Waveform>>,
}

impl UpcomingWaveform {
    fn matches(&self, track: &LibraryTrack) -> bool {
        self.id == track.id
            && self.path == track.path
            && self.modified == track.file_modified_at
            && self.size == track.file_size
    }
}

impl PlaybackStore {
    pub(super) fn preload_waveform(&mut self, next: Option<&LibraryTrack>, cx: &Context<Self>) {
        let next = next
            .filter(|t| !t.is_network_stream() || t.is_soundcloud())
            .filter(|t| self.track.as_ref().is_none_or(|current| current.id != t.id));
        if let Some(previous) = &self.next_waveform {
            if next.is_some_and(|t| previous.matches(t)) {
                return;
            }
            previous.cancel.store(true, Ordering::Relaxed);
            self.next_waveform = None;
        }
        let Some(track) = next else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        let task = if track.is_soundcloud() {
            self.integrations
                .read(cx)
                .fetch_soundcloud_waveform(track, cx)
        } else {
            let paths = self.library.read(cx).paths();
            let dirs = CacheDirs {
                waveforms: paths.waveforms(),
                bpm: paths.bpm(),
            };
            let track = track.clone();
            let cancel = cancel.clone();
            cx.background_executor().spawn(async move {
                let wanted = Wanted {
                    waveform: true,
                    ..Wanted::default()
                };
                analysis::run(&dirs, &track, wanted, &cancel).ok()?.waveform
            })
        };
        self.next_waveform = Some(UpcomingWaveform {
            id: track.id.clone(),
            path: track.path.clone(),
            modified: track.file_modified_at,
            size: track.file_size,
            cancel,
            task,
        });
    }

    pub(super) fn load_waveform(&mut self, track: &LibraryTrack, cx: &mut Context<Self>) {
        if let Some(prev) = self.waveform_cancel.take() {
            prev.store(true, Ordering::Relaxed);
        }
        self._pending_waveform_task = None;
        self._waveform_task = None;
        let loudness = self.apply_known_gain(track, cx);
        let repeat = self.track.as_ref().is_some_and(|t| {
            t.id == track.id
                && t.path == track.path
                && t.file_modified_at == track.file_modified_at
                && t.file_size == track.file_size
        });
        if !repeat {
            self.set_waveform(None);
        }
        let prepared = self.next_waveform.take().filter(|next| {
            if next.matches(track) {
                return true;
            }
            next.cancel.store(true, Ordering::Relaxed);
            false
        });
        let (cancel, task) = match prepared {
            Some(next) => (next.cancel, Some(next.task)),
            None => (Arc::new(AtomicBool::new(false)), None),
        };
        self.waveform_cancel = Some(cancel.clone());
        let task = task.or_else(|| {
            (track.is_soundcloud() && self.waveform.is_none()).then(|| {
                self.integrations
                    .read(cx)
                    .fetch_soundcloud_waveform(track, cx)
            })
        });
        if let Some(mut task) = task {
            match (&mut task).now_or_never() {
                // Start the sweep at handoff, even when preloading finished earlier.
                Some(Some(waveform)) => self.set_waveform(Some(Arc::new(waveform))),
                Some(None) => {}
                None => {
                    let id = track.id.clone();
                    self._pending_waveform_task = Some(cx.spawn(async move |this, cx| {
                        if let Some(waveform) = task.await {
                            let _ = this.update(cx, |this, cx| {
                                if this.track.as_ref().is_some_and(|t| t.id == id) {
                                    this.set_waveform(Some(Arc::new(waveform)));
                                    cx.notify();
                                }
                            });
                        }
                    }));
                }
            }
        }
        if track.is_remote() {
            return;
        }
        let wanted = Wanted {
            waveform: self.waveform.is_none() && self._pending_waveform_task.is_none(),
            bpm: analysis::needs_bpm(track),
            loudness,
            key: false,
        };
        if wanted.waveform || wanted.bpm || wanted.loudness {
            self._waveform_task = Some(self.analyse(track, wanted, cancel, cx));
        }
    }

    /// Re-applies the gain when Normalize volume, volume boost, or ReplayGain mode changed.
    pub(super) fn normalization_changed(&mut self, cx: &mut Context<Self>) {
        let settings = &self.shell(cx).settings.playback;
        let current = (
            settings.normalize_volume,
            settings.volume_boost_enabled,
            settings.replay_gain_mode,
        );
        if current == self.normalization_settings {
            return;
        }
        let Some(track) = self.track.clone() else {
            self.normalization_settings = current;
            return;
        };
        if self.apply_known_gain(&track, cx) && !track.is_remote() {
            if let Some(prev) = self.loudness_cancel.take() {
                prev.store(true, Ordering::Relaxed);
            }
            let wanted = Wanted {
                loudness: true,
                ..Wanted::default()
            };
            let cancel = Arc::new(AtomicBool::new(false));
            self.loudness_cancel = Some(cancel.clone());
            self._loudness_task = Some(self.analyse(&track, wanted, cancel, cx));
        }
    }

    /// Sets the normalisation gain from a ReplayGain tag or a loudness measured earlier. Returns
    /// whether the track still has to be measured.
    fn apply_known_gain(&mut self, track: &LibraryTrack, cx: &mut Context<Self>) -> bool {
        let settings = self.shell(cx).settings.sound();
        self.normalization_settings = (
            settings.normalize_volume,
            settings.volume_boost_enabled,
            settings.replay_gain_mode,
        );
        if !settings.normalize_volume {
            self.player.set_normalization_gain(1.0, &settings);
            return false;
        }
        let max_gain_db = normalization::max_gain_db(settings.volume_boost_enabled);
        if !self.loudness.contains_key(&track.id) && !track.is_remote() {
            let dir = self.library.read(cx).paths().bpm();
            if let Some(db) = playhead_core::cache::read_loudness(&dir, &track.id, &track.path) {
                self.loudness.insert(track.id.clone(), db);
            }
        }
        let known = normalization::replay_gain_for_mode(track, settings.replay_gain_mode, max_gain_db)
            .or_else(|| {
                self.loudness
                    .get(&track.id)
                    .map(|db| normalization::gain(*db, max_gain_db))
            });
        log::debug!("normalization gain for {}: {known:?}", track.id);
        self.player
            .set_normalization_gain(known.unwrap_or(1.0), &settings);
        known.is_none()
    }

    fn analyse(
        &self,
        track: &LibraryTrack,
        wanted: Wanted,
        cancel: Arc<AtomicBool>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Task<()> {
        let paths = self.library.read(cx).paths();
        let dirs = CacheDirs {
            waveforms: paths.waveforms(),
            bpm: paths.bpm(),
        };
        let track = track.clone();
        let id = track.id.clone();
        let task = cx
            .background_executor()
            .spawn(async move { analysis::run(&dirs, &track, wanted, &cancel) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(analysed) => this.analysed(&id, wanted, analysed, cx),
                Err(error) => log::warn!("could not analyse track {id}: {error}"),
            });
        })
    }

    fn analysed(&mut self, id: &str, wanted: Wanted, analysed: Analysed, cx: &mut Context<Self>) {
        if let Some(db) = analysed.loudness_db {
            self.loudness.insert(id.to_string(), db);
            if let Some(track) = self.track.as_ref().filter(|t| t.id == id && !t.is_remote()) {
                let dir = self.library.read(cx).paths().bpm();
                let _ = playhead_core::cache::write_loudness(&dir, id, &track.path, db);
            }
        }
        if self.track.as_ref().is_none_or(|track| track.id != id) {
            return;
        }
        if wanted.waveform {
            self.set_waveform(analysed.waveform.map(Arc::new));
        }
        let track = self.track.as_mut();
        let bpm = analysed
            .bpm
            .filter(|bpm| track.is_some_and(|track| analysis::apply_bpm(track, *bpm)));
        if let Some(bpm) = bpm {
            if let Some(external) = self.external_tracks.get_mut(id) {
                analysis::apply_bpm(external, bpm);
            } else {
                let id = id.to_string();
                self.library.update(cx, |library, cx| {
                    library.apply_analysis(&[(id, bpm)], Vec::new(), cx)
                });
            }
        }
        if analysed.loudness_db.is_some() {
            if let Some(track) = self.track.clone() {
                self.apply_known_gain(&track, cx);
            }
        }
        cx.notify();
    }
}
