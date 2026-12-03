//! Watches library folders for added, removed, renamed or changed audio files and reports each
//! changed folder once things settle, so the app can rescan it.
//!
//! It uses the system's recursive notifications (FSEvents, ReadDirectoryChangesW, inotify) and
//! keeps the rules of the JavaScript watcher it replaces: the same ignored folders and the same
//! 650 ms quiet period before a folder is reported.

use std::collections::HashMap;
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

enum Message {
    Changed(String),
    Stop,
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
        let (sender, receiver) = mpsc::channel::<Message>();
        let extensions: Vec<String> = extensions
            .iter()
            .map(|extension| extension.to_lowercase())
            .collect();
        let event_folders = folders.clone();
        let event_sender = sender.clone();
        let mut watcher =
            notify::recommended_watcher(move |result: notify::Result<Event>| match result {
                Ok(event) => {
                    for id in changed_folders(&event, &event_folders, &extensions) {
                        let _ = event_sender.send(Message::Changed(id));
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
                loop {
                    let timeout = deadlines
                        .values()
                        .min()
                        .map(|deadline| deadline.saturating_duration_since(Instant::now()))
                        .unwrap_or(Duration::from_secs(3600));
                    match receiver.recv_timeout(timeout) {
                        Ok(Message::Changed(id)) => {
                            deadlines.insert(id, Instant::now() + quiet_period);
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
                        on_change(id);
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

fn has_audio_extension(path: &Path, extensions: &[String]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| format!(".{}", extension.to_lowercase()))
        .is_some_and(|extension| extensions.contains(&extension))
}

/// The ids of the watched folders this event should rescan.
fn changed_folders(event: &Event, folders: &[WatchedFolder], extensions: &[String]) -> Vec<String> {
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
    let mut ids = Vec::new();
    for path in &event.paths {
        if !relevant(path) {
            continue;
        }
        for folder in folders {
            let Ok(relative) = path.strip_prefix(&folder.path) else {
                continue;
            };
            let ignored = relative.components().any(|component| match component {
                Component::Normal(name) => name
                    .to_str()
                    .is_some_and(|name| IGNORED_DIRECTORY_NAMES.contains(&name)),
                _ => false,
            });
            if !ignored && !ids.contains(&folder.id) {
                ids.push(folder.id.clone());
            }
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn filters_events_like_the_javascript_watcher() {
        let folders = vec![WatchedFolder {
            id: "music".into(),
            path: PathBuf::from("/music"),
        }];
        let extensions = vec![".mp3".to_string()];
        let event = |kind: EventKind, path: &str| Event::new(kind).add_path(PathBuf::from(path));
        let changed = |event: Event| changed_folders(&event, &folders, &extensions);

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
