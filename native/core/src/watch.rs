//! Watches library folders for added, removed, renamed or changed audio files and reports each
//! changed folder once things settle, so the app can rescan it.
//!
//! It uses the system's recursive notifications (FSEvents, ReadDirectoryChangesW, inotify) and
//! keeps the rules of the JavaScript watcher it replaces: the same ignored folders and the same
//! 650 ms quiet period before a folder is reported.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use notify::event::{CreateKind, ModifyKind, RemoveKind};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// Build output and tool folders that never hold a library's music.
const IGNORED_DIRECTORY_NAMES: &[&str] = &[
    ".cache",
    ".git",
    ".next",
    ".nuxt",
    ".output",
    ".parcel-cache",
    ".svelte-kit",
    ".turbo",
    ".venv",
    ".vite",
    "bower_components",
    "build",
    "coverage",
    "dist",
    "node_modules",
    "target",
    "vendor",
];

#[derive(Debug, Clone)]
pub struct WatchedFolder {
    pub id: String,
    pub path: PathBuf,
}

pub type ChangeHandler = Arc<dyn Fn(String) + Send + Sync>;
pub type DetailedChangeHandler = Arc<dyn Fn(String, Vec<PathBuf>) + Send + Sync>;

enum Message {
    Changed(String, Option<PathBuf>),
    Stop,
}

#[derive(Debug, Clone)]
struct NormalizedFolder {
    id: String,
    path: PathBuf,
    canonical_path: PathBuf,
}

impl NormalizedFolder {
    fn from_watched(folder: &WatchedFolder) -> Self {
        Self {
            id: folder.id.clone(),
            path: folder.path.clone(),
            canonical_path: normalize_watch_path(&folder.path),
        }
    }
}

pub struct LibraryWatcher {
    // Dropping the watcher ends the system subscription.
    _watcher: RecommendedWatcher,
    sender: Sender<Message>,
    thread: Option<JoinHandle<()>>,
}

impl LibraryWatcher {
    /// Starts watching. Fails if any folder cannot be watched recursively, so the caller can fall
    /// back to another watcher.
    pub fn start(
        folders: Vec<WatchedFolder>,
        extensions: Vec<String>,
        quiet_period: Duration,
        on_change: ChangeHandler,
    ) -> Result<Self, String> {
        Self::start_with_paths(
            folders,
            extensions,
            quiet_period,
            Arc::new(move |id, _| on_change(id)),
        )
    }

    /// Starts watching and reports both the changed folder id and any changed audio file paths
    /// within it, mapped back onto the folder's configured root path.
    pub fn start_with_paths(
        folders: Vec<WatchedFolder>,
        extensions: Vec<String>,
        quiet_period: Duration,
        on_change: DetailedChangeHandler,
    ) -> Result<Self, String> {
        let (sender, receiver) = mpsc::channel::<Message>();
        let extensions: Vec<String> = extensions
            .iter()
            .map(|extension| extension.to_lowercase())
            .collect();
        let event_folders: Vec<NormalizedFolder> = folders
            .iter()
            .map(NormalizedFolder::from_watched)
            .collect();
        let event_sender = sender.clone();
        let mut watcher =
            notify::recommended_watcher(move |result: notify::Result<Event>| match result {
                Ok(event) => {
                    for (id, file) in changed_folders(&event, &event_folders, &extensions) {
                        let _ = event_sender.send(Message::Changed(id, file));
                    }
                }
                Err(error) => eprintln!("Music folder watching interrupted: {error}"),
            })
            .map_err(|error| error.to_string())?;
        for folder in &folders {
            watcher
                .watch(&folder.path, RecursiveMode::Recursive)
                .map_err(|error| format!("{}: {error}", folder.path.display()))?;
        }

        let thread = std::thread::Builder::new()
            .name("playhead-folder-watch".into())
            .spawn(move || {
                // Each folder is reported once no event has touched it for the quiet period.
                let mut deadlines: HashMap<String, Instant> = HashMap::new();
                let mut paths_by_folder: HashMap<String, HashSet<PathBuf>> = HashMap::new();
                loop {
                    let timeout = deadlines
                        .values()
                        .min()
                        .map(|deadline| deadline.saturating_duration_since(Instant::now()))
                        .unwrap_or(Duration::from_secs(3600));
                    match receiver.recv_timeout(timeout) {
                        Ok(Message::Changed(id, file)) => {
                            deadlines.insert(id.clone(), Instant::now() + quiet_period);
                            if let Some(file) = file {
                                paths_by_folder.entry(id).or_default().insert(file);
                            }
                        }
                        Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                    let now = Instant::now();
                    let due: Vec<String> = deadlines
                        .iter()
                        .filter(|(_, deadline)| **deadline <= now)
                        .map(|(id, _)| id.clone())
                        .collect();
                    for id in due {
                        deadlines.remove(&id);
                        let changed_paths: Vec<PathBuf> = paths_by_folder
                            .remove(&id)
                            .map(|set| set.into_iter().collect())
                            .unwrap_or_default();
                        on_change(id, changed_paths);
                    }
                }
            })
            .map_err(|error| error.to_string())?;

        Ok(Self {
            _watcher: watcher,
            sender,
            thread: Some(thread),
        })
    }

    pub fn close(&mut self) {
        let _ = self.sender.send(Message::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for LibraryWatcher {
    fn drop(&mut self) {
        self.close();
    }
}

/// Watches a small set of directories (non-recursively) and reports when any of the target files
/// (exact paths or a case-insensitive sidecar filename in the primary directory) changes. Used to
/// live-reload lyrics without chokidar.
pub struct FileWatcher {
    _watcher: RecommendedWatcher,
    sender: Sender<Message>,
    thread: Option<JoinHandle<()>>,
}

impl FileWatcher {
    pub fn start(
        directories: Vec<PathBuf>,
        exact_paths: Vec<PathBuf>,
        sidecar_dir: Option<PathBuf>,
        sidecar_name_lower: Option<String>,
        quiet_period: Duration,
        on_change: ChangeHandler,
    ) -> Result<Self, String> {
        let (sender, receiver) = mpsc::channel::<Message>();
        let event_sender = sender.clone();
        let normalized_exact: Vec<PathBuf> = exact_paths
            .into_iter()
            .map(|p| normalize_watch_path(&p))
            .collect();
        let normalized_sidecar_dir = sidecar_dir.map(|p| normalize_watch_path(&p));
        let mut watcher =
            notify::recommended_watcher(move |result: notify::Result<Event>| match result {
                Ok(event) => {
                    if matches!(event.kind, EventKind::Access(_)) {
                        return;
                    }
                    let matched = event.paths.iter().any(|path| {
                        let candidate = normalize_watch_path(path);
                        if normalized_exact.contains(&candidate) {
                            return true;
                        }
                        if let (Some(dir), Some(expected)) =
                            (&normalized_sidecar_dir, &sidecar_name_lower)
                        {
                            let parent_matches = candidate
                                .parent()
                                .map(normalize_watch_path)
                                .is_some_and(|parent| parent == *dir);
                            let name_matches = candidate
                                .file_name()
                                .and_then(|n| n.to_str())
                                .is_some_and(|n| n.to_lowercase() == *expected);
                            return parent_matches && name_matches;
                        }
                        false
                    });
                    if matched {
                        let _ = event_sender.send(Message::Changed(String::new(), None));
                    }
                }
                Err(_) => {
                    // Explicit refresh remains available if a volume stops being watchable.
                }
            })
            .map_err(|error| error.to_string())?;

        for directory in &directories {
            watcher
                .watch(directory, RecursiveMode::NonRecursive)
                .map_err(|error| format!("{}: {error}", directory.display()))?;
        }

        let thread = std::thread::Builder::new()
            .name("playhead-file-watch".into())
            .spawn(move || {
                let mut deadline: Option<Instant> = None;
                loop {
                    let timeout = deadline
                        .map(|d| d.saturating_duration_since(Instant::now()))
                        .unwrap_or(Duration::from_secs(3600));
                    match receiver.recv_timeout(timeout) {
                        Ok(Message::Changed(_, _)) => {
                            deadline = Some(Instant::now() + quiet_period);
                        }
                        Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                    if let Some(d) = deadline {
                        if d <= Instant::now() {
                            deadline = None;
                            on_change(String::new());
                        }
                    }
                }
            })
            .map_err(|error| error.to_string())?;

        Ok(Self {
            _watcher: watcher,
            sender,
            thread: Some(thread),
        })
    }

    pub fn close(&mut self) {
        let _ = self.sender.send(Message::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for FileWatcher {
    fn drop(&mut self) {
        self.close();
    }
}

fn normalize_watch_path(path: &Path) -> PathBuf {
    // Canonicalize the parent directory when the file itself may not exist yet (e.g. a newly
    // created or deleted sidecar .lrc), so symlinks like /var -> /private/var match.
    if let Ok(canon) = std::fs::canonicalize(path) {
        return canon;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        if let Ok(canon_parent) = std::fs::canonicalize(parent) {
            return canon_parent.join(name);
        }
    }
    path.to_path_buf()
}

fn has_audio_extension(path: &Path, extensions: &[String]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| format!(".{}", extension.to_lowercase()))
        .is_some_and(|extension| extensions.contains(&extension))
}

/// The watched folders this event should rescan, paired with the specific audio file path when
/// the event targets an audio file.
fn changed_folders(
    event: &Event,
    folders: &[NormalizedFolder],
    extensions: &[String],
) -> Vec<(String, Option<PathBuf>)> {
    let relevant = |path: &Path| -> bool {
        match event.kind {
            EventKind::Access(_) => false,
            // A file the library cannot hold appearing or going away changes nothing.
            EventKind::Create(CreateKind::File) | EventKind::Remove(RemoveKind::File) => {
                has_audio_extension(path, extensions)
            }
            // Folders, renames and unknown events can move whole albums in or out.
            EventKind::Create(_)
            | EventKind::Remove(_)
            | EventKind::Modify(ModifyKind::Name(_)) => true,
            EventKind::Any | EventKind::Other => true,
            // Edited files only matter when they are audio files (tags rewritten, for instance).
            EventKind::Modify(_) => has_audio_extension(path, extensions),
        }
    };
    let mut hits = Vec::new();
    for path in &event.paths {
        if !relevant(path) {
            continue;
        }
        let is_audio = has_audio_extension(path, extensions);
        let canonical = normalize_watch_path(path);
        for folder in folders {
            let relative = path
                .strip_prefix(&folder.path)
                .or_else(|_| canonical.strip_prefix(&folder.canonical_path));
            let Ok(relative) = relative else {
                continue;
            };
            let ignored = relative.components().any(|component| match component {
                Component::Normal(name) => name.to_str().is_some_and(|name| {
                    name.starts_with('.')
                        || name == "__MACOSX"
                        || IGNORED_DIRECTORY_NAMES.contains(&name)
                }),
                _ => false,
            });
            if !ignored {
                let mapped = is_audio.then(|| folder.path.join(relative));
                let entry = (folder.id.clone(), mapped);
                if !hits.contains(&entry) {
                    hits.push(entry);
                }
            }
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn filters_events_like_the_javascript_watcher() {
        let folders = vec![NormalizedFolder::from_watched(&WatchedFolder {
            id: "music".into(),
            path: PathBuf::from("/music"),
        })];
        let extensions = vec![".mp3".to_string()];
        let event = |kind: EventKind, path: &str| Event::new(kind).add_path(PathBuf::from(path));
        let changed = |event: Event| {
            changed_folders(&event, &folders, &extensions)
                .into_iter()
                .map(|(id, _)| id)
                .collect::<Vec<_>>()
        };

        assert_eq!(
            changed(event(EventKind::Create(CreateKind::File), "/music/a.mp3")),
            vec!["music"]
        );
        assert!(changed(event(EventKind::Create(CreateKind::File), "/music/a.txt")).is_empty());
        assert_eq!(
            changed(event(EventKind::Create(CreateKind::Folder), "/music/Album")),
            vec!["music"]
        );
        assert!(changed(event(
            EventKind::Create(CreateKind::File),
            "/music/node_modules/a.mp3"
        ))
        .is_empty());
        assert!(changed(event(EventKind::Create(CreateKind::File), "/other/a.mp3")).is_empty());
        assert!(changed(event(
            EventKind::Modify(ModifyKind::Any),
            "/music/cover.jpg"
        ))
        .is_empty());
        assert!(changed(event(
            EventKind::Create(CreateKind::File),
            "/music/._003 John Coltrane.mp3"
        ))
        .is_empty());
        assert!(changed(event(
            EventKind::Create(CreateKind::File),
            "/music/.Trashes/a.mp3"
        ))
        .is_empty());
        assert!(changed(event(
            EventKind::Create(CreateKind::File),
            "/music/__MACOSX/a.mp3"
        ))
        .is_empty());
    }

    #[test]
    fn reports_a_folder_once_after_changes_settle() {
        let root = std::env::temp_dir().join(format!("playhead-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let reports = Arc::new(Mutex::new(Vec::new()));
        let sink = reports.clone();
        let mut watcher = LibraryWatcher::start(
            vec![WatchedFolder {
                id: "music".into(),
                path: root.clone(),
            }],
            vec![".mp3".into()],
            Duration::from_millis(300),
            Arc::new(move |id| sink.lock().unwrap().push(id)),
        )
        .unwrap();
        // FSEvents can deliver events from just before the watch started; let those pass.
        std::thread::sleep(Duration::from_millis(500));
        reports.lock().unwrap().clear();
        for index in 0..5 {
            std::fs::write(root.join(format!("{index}.mp3")), b"x").unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(1500));
        watcher.close();
        assert_eq!(*reports.lock().unwrap(), vec!["music".to_string()]);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
