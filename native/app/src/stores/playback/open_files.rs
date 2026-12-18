//! Opening and playing local audio files directly from the OS (File Explorer, Finder, Linux file
//! managers, CLI arguments, or drag-and-drop).
//!
//! Files already inside a scanned library folder resolve to their existing `LibraryTrack` (so
//! playlists, cue points, loved state, and tags stay intact). Standalone files outside the library
//! are read on the fly via `playhead_model::scan::read_track` and kept in `external_tracks` in
//! memory so playback, waveforms, artwork, queue, and OS Now Playing all work without modifying
//! the user's library folders.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use futures::StreamExt;
use gpui_kit::Context;
use playhead_model::list::DropEdge;
use playhead_model::queue;
use playhead_model::records::LibraryTrack;

use super::{LoadStart, PlaybackStore};

/// Prefix for standalone audio files opened outside any library folder so they can be identified
/// in O(1) across restarts and kept out of library-only actions and persisted session state.
const EXTERNAL_TRACK_PREFIX: &str = "ext:";

/// Returns whether `id` refers to a standalone outside-library file opened directly from the OS.
pub fn is_external_track_id(id: &str) -> bool {
    id.starts_with(EXTERNAL_TRACK_PREFIX)
}

/// Burst window for grouping multiple single-file launches from Windows Explorer (selecting N
/// files and pressing Enter invokes `"Playhead.exe" "%1"` once per file within a few hundred ms).
const BURST_WINDOW: Duration = Duration::from_millis(600);

enum ResolvedFile {
    InLibrary(LibraryTrack),
    External(LibraryTrack),
}

impl PlaybackStore {
    /// Drops any ephemeral outside-library `"ext:"` entries left in the saved session from an
    /// earlier run so restarts never carry dead queue rows or unresolvable active track IDs.
    pub(super) fn prune_external_session(&self, cx: &mut Context<Self>) {
        let needs_prune = {
            let session = &self.shell(cx).settings.session;
            session
                .active_track_id
                .as_deref()
                .is_some_and(is_external_track_id)
                || session
                    .queue
                    .items
                    .iter()
                    .any(|item| is_external_track_id(&item.track_id))
                || session
                    .queue
                    .shuffled_items
                    .iter()
                    .any(|item| is_external_track_id(&item.track_id))
        };
        if !needs_prune {
            return;
        }
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| {
                let session = &mut shell.settings.session;
                if session
                    .active_track_id
                    .as_deref()
                    .is_some_and(is_external_track_id)
                {
                    session.active_track_id = None;
                }
                session
                    .queue
                    .items
                    .retain(|item| !is_external_track_id(&item.track_id));
                session
                    .queue
                    .shuffled_items
                    .retain(|item| !is_external_track_id(&item.track_id));
                if let Some(active_id) = session.queue.active_item_id.as_deref() {
                    let still_present = session
                        .queue
                        .items
                        .iter()
                        .any(|item| item.id == active_id);
                    if !still_present {
                        session.queue.active_item_id = None;
                    }
                }
            })
        });
    }

    pub(super) fn listen_for_open_files(&mut self, cx: &mut Context<Self>) {
        let Some(mut rx) = crate::platform::open_files::take_receiver() else {
            return;
        };
        self._open_files_listener = Some(cx.spawn(async move |this, cx| {
            while let Some(paths) = rx.next().await {
                cx.update(crate::platform::menu::reveal_main_window);
                let _ = this.update(cx, |this, cx| this.open_audio_files(paths, cx));
            }
        }));
    }

    /// Opens and plays one or more audio file paths directly.
    ///
    /// Rapid back-to-back opens within [`BURST_WINDOW`] append to the current opened-files queue
    /// instead of interrupting the first track (matching Explorer's per-file launch behavior).
    pub fn open_audio_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let paths: Vec<PathBuf> = paths
            .into_iter()
            .filter(|p| crate::platform::open_files::is_supported_audio_path(p) && p.is_file())
            .collect();
        if paths.is_empty() {
            return;
        }
        let append = self
            .last_external_open
            .is_some_and(|at| at.elapsed() < BURST_WINDOW);
        self.last_external_open = Some(Instant::now());
        self.pending_open_files.push_back((paths, append));
        if self._open_files_task.is_none() {
            self.drain_open_files(cx);
        }
    }

    fn drain_open_files(&mut self, cx: &mut Context<Self>) {
        let Some((paths, append)) = self.pending_open_files.pop_front() else {
            self._open_files_task = None;
            return;
        };

        // Resolve library matches immediately (fast indexed SQLite lookup); read unknown files off
        // the UI thread so large FLAC/DSD tags or embedded covers never stall rendering.
        let mut slots: Vec<Result<ResolvedFile, PathBuf>> = Vec::with_capacity(paths.len());
        let mut need_read = Vec::new();
        {
            let library = self.library.read(cx);
            let store = library.store();
            for path in paths {
                if let Ok(Some(track)) = store.track_by_path(&path) {
                    slots.push(Ok(ResolvedFile::InLibrary(track)));
                } else {
                    need_read.push((slots.len(), path.clone()));
                    slots.push(Err(path));
                }
            }
        }

        if need_read.is_empty() {
            let resolved: Vec<ResolvedFile> = slots.into_iter().filter_map(Result::ok).collect();
            self.apply_opened_files(resolved, append, cx);
            self.drain_open_files(cx);
            return;
        }

        let artwork_dir = self.library.read(cx).paths().artwork();
        let read_task = cx.background_executor().spawn(async move {
            let mut results = Vec::with_capacity(need_read.len());
            for (slot, path) in need_read {
                match playhead_model::scan::read_track(&path, "", &artwork_dir, None) {
                    Ok(mut track) => {
                        track.id = format!("{EXTERNAL_TRACK_PREFIX}{}", track.id);
                        results.push((slot, Some(track)));
                    }
                    Err(error) => {
                        log::warn!("could not open audio file {}: {error}", path.display());
                        results.push((slot, None));
                    }
                }
            }
            results
        });

        self._open_files_task = Some(cx.spawn(async move |this, cx| {
            let read = read_task.await;
            let _ = this.update(cx, |this, cx| {
                for (slot, track) in read {
                    if let Some(track) = track {
                        slots[slot] = Ok(ResolvedFile::External(track));
                    }
                }
                let resolved: Vec<ResolvedFile> = slots.into_iter().filter_map(Result::ok).collect();
                this.apply_opened_files(resolved, append, cx);
                this._open_files_task = None;
                this.drain_open_files(cx);
            });
        }));
    }

    fn apply_opened_files(
        &mut self,
        resolved: Vec<ResolvedFile>,
        append: bool,
        cx: &mut Context<Self>,
    ) {
        if resolved.is_empty() {
            return;
        }
        let mut tracks = Vec::with_capacity(resolved.len());
        for entry in resolved {
            match entry {
                ResolvedFile::InLibrary(track) => tracks.push(track),
                ResolvedFile::External(track) => {
                    self.external_tracks.insert(track.id.clone(), track.clone());
                    tracks.push(track);
                }
            }
        }
        let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        let has_active_track = self.track.is_some();

        if append && has_active_track {
            self.library.update(cx, |library, cx| {
                library.update_session(cx, |shell| {
                    let shuffle = shell.settings.session.shuffle_enabled;
                    queue::add_tracks(
                        &mut shell.settings.session.queue,
                        &ids,
                        None,
                        DropEdge::After,
                        shuffle,
                    );
                })
            });
            self.sync_gapless_next(cx);
            cx.notify();
            return;
        }

        let first = tracks.into_iter().next().expect("resolved is non-empty");
        let panel_open = self.shell(cx).settings.session.queue.panel_open;
        let mut next = queue::build(&ids, &first.id, None, &Default::default(), false);
        next.panel_open = panel_open;
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| shell.settings.session.queue = next)
        });
        self.load_at(first, true, LoadStart::Fresh, cx);
    }
}
