//! Folder scans (`scan-service.ts`, and `addFolder`, `addFolderPaths` and `rescanLibrary` in
//! `App.tsx`): one scan at a time, files read off the main thread, and each folder merged into
//! the library as soon as it finishes.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use gpui_kit::{Context, Entity, EventEmitter, Task};
use playhead_model::records::LibraryTrack;
use playhead_model::scan::{
    scan_folder_with_reread, ForceReread, ScanError, ScanOptions, ScannedFolder,
};

use super::{LibraryStore, SearchDb};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanKind {
    /// Folders picked in the dialog or dropped on the window; each one shows "Folder added".
    Add,
    /// Every folder again: rescan on launch, or a change of file formats.
    Rescan,
    /// Rebuild index in Settings: a rescan that says "Library index rebuilt." when done.
    Rebuild,
    /// A watched folder changed on disk.
    Watch,
}

impl ScanKind {
    /// Electron's fallback message when a scan fails without one of its own.
    fn fallback(self) -> &'static str {
        match self {
            Self::Add => "Could not scan that folder.",
            Self::Rescan | Self::Rebuild => "Could not rescan the library.",
            Self::Watch => "Could not rescan changed folder.",
        }
    }
}

pub enum ScanEvent {
    FolderAdded { name: String, tracks: usize },
    Failed(String),
    Finished(ScanKind),
}

struct Job {
    path: String,
    /// Track ids currently in this folder, loaded from SQLite on the background thread so starting
    /// a scan never blocks the UI thread on 100k-track folders.
    existing_ids: Vec<String>,
    /// Files to re-read even when their size and timestamps did not change.
    force: ForceReread,
}

type FolderResult = Result<(ScannedFolder, HashMap<String, LibraryTrack>), ScanError>;

pub struct ScanStore {
    library: Entity<LibraryStore>,
    cancel: Arc<AtomicBool>,
    task: Option<Task<()>>,
}

impl EventEmitter<ScanEvent> for ScanStore {}

impl ScanStore {
    pub fn new(library: Entity<LibraryStore>) -> Self {
        Self {
            library,
            cancel: Arc::new(AtomicBool::new(false)),
            task: None,
        }
    }

    pub fn running(&self) -> bool {
        self.task.is_some()
    }

    /// Starts a scan of `paths`. Returns false when one is already running, as Electron's
    /// `startScan` does.
    pub fn scan(&mut self, paths: Vec<String>, kind: ScanKind, cx: &mut Context<Self>) -> bool {
        self.scan_with_changed(paths, HashMap::new(), kind, cx)
    }

    /// Starts a watch-triggered rescan of `paths`, forcing a re-read of any specific files the
    /// filesystem watcher reported as modified.
    pub fn scan_changed(
        &mut self,
        paths: Vec<String>,
        changed_by_folder: HashMap<String, HashSet<String>>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.scan_with_changed(paths, changed_by_folder, ScanKind::Watch, cx)
    }

    fn scan_with_changed(
        &mut self,
        paths: Vec<String>,
        mut changed_by_folder: HashMap<String, HashSet<String>>,
        kind: ScanKind,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.running() {
            return false;
        }
        let mut unique: Vec<String> = Vec::new();
        for path in paths {
            if !unique.contains(&path) {
                unique.push(path);
            }
        }
        if unique.is_empty() {
            return false;
        }
        let (jobs, options, artwork, search_db) = {
            let library = self.library.read(cx);
            let jobs: Vec<Job> = unique
                .into_iter()
                .map(|path| {
                    let existing_ids = library
                        .shell()
                        .folders
                        .iter()
                        .find(|folder| folder.path == path)
                        .map(|folder| folder.track_ids.clone())
                        .unwrap_or_default();
                    let force = match kind {
                        ScanKind::Rebuild => ForceReread::All,
                        ScanKind::Watch => match changed_by_folder.remove(&path) {
                            Some(files) if !files.is_empty() => ForceReread::Paths(files),
                            _ => ForceReread::None,
                        },
                        ScanKind::Add | ScanKind::Rescan => ForceReread::None,
                    };
                    Job {
                        path,
                        existing_ids,
                        force,
                    }
                })
                .collect();
            let options = ScanOptions::from_settings(&library.shell().settings.library);
            (
                jobs,
                options,
                library.paths().artwork(),
                library.search_db().clone(),
            )
        };
        self.library
            .update(cx, |library, cx| library.set_scanning(true, cx));
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        self.task = Some(cx.spawn(async move |this, cx| {
            let total = jobs.len();
            for (index, job) in jobs.into_iter().enumerate() {
                let result = read_folder(
                    job,
                    options.clone(),
                    artwork.clone(),
                    search_db.clone(),
                    cancel.clone(),
                    cx,
                )
                .await;
                let last = index + 1 == total;
                let go_on = this
                    .update(cx, |this, cx| this.finish_folder(result, kind, last, cx))
                    .unwrap_or(false);
                if !go_on {
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.task = None;
                this.library
                    .update(cx, |library, cx| library.set_scanning(false, cx));
                cx.emit(ScanEvent::Finished(kind));
            });
        }));
        true
    }

    /// Stops a running scan; the folders already merged stay.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    fn finish_folder(
        &mut self,
        result: FolderResult,
        kind: ScanKind,
        last: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        match result {
            Ok((scanned, previous)) => {
                let name = scanned.folder.name.clone();
                let tracks = scanned.tracks.len();
                // Only an added folder moves the selection, and only the last one.
                let select = kind == ScanKind::Add && last;
                self.library.update(cx, |library, cx| {
                    library.apply_scan(scanned, &previous, select, cx)
                });
                if kind == ScanKind::Add {
                    cx.emit(ScanEvent::FolderAdded { name, tracks });
                }
                true
            }
            Err(ScanError::Cancelled) => false,
            Err(error) => {
                let message = error.to_string();
                let message = if message.is_empty() {
                    kind.fallback().to_string()
                } else {
                    message
                };
                log::warn!("scan failed: {message}");
                cx.emit(ScanEvent::Failed(message));
                false
            }
        }
    }
}

async fn read_folder(
    job: Job,
    options: ScanOptions,
    artwork: PathBuf,
    search_db: SearchDb,
    cancel: Arc<AtomicBool>,
    cx: &mut gpui_kit::AsyncApp,
) -> FolderResult {
    cx.background_executor()
        .spawn(async move {
            let Job {
                path,
                existing_ids,
                force,
            } = job;
            let existing: HashMap<String, LibraryTrack> = if existing_ids.is_empty() {
                HashMap::new()
            } else {
                search_db
                    .read(|store| store.tracks_by_ids(&existing_ids))
                    .unwrap_or_else(|error| {
                        log::warn!("could not read {path}'s tracks before scanning: {error}");
                        Vec::new()
                    })
                    .into_iter()
                    .map(|track| (track.id.clone(), track))
                    .collect()
            };
            scan_folder_with_reread(&path, &options, &existing, &force, &artwork, &cancel, |_| {})
                .map(|scanned| (scanned, existing))
        })
        .await
}
