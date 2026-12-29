//! Finds the audio files under a music folder, reading directories on several threads.
//!
//! Build and dependency folders, hidden dotfiles/folders (including macOS `._*` AppleDouble
//! resource forks and `.Trashes`/`.Spotlight-V100`), and `__MACOSX` archive metadata folders are
//! skipped. A folder that looks like a code project stops the scan, symlinks are not followed, and
//! any directory that cannot be read fails the whole scan, so an incomplete rescan never looks
//! successful. Each file's size and modification time come with it, so unchanged tracks can be
//! reused without another `stat`.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use parking_lot::{Condvar, Mutex};

use crate::tags::io_error_code;

const IGNORED_DIRECTORY_NAMES: &[&str] = &[
    ".cache",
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
const BLOCKED_DIRECTORY_NAMES: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "bower_components",
    "node_modules",
    "vendor",
];
const BLOCKED_FILE_NAMES: &[&str] = &[
    "bun.lock",
    "Cargo.toml",
    "composer.json",
    "go.mod",
    "package-lock.json",
    "package.json",
    "pyproject.toml",
    "requirements.txt",
    "yarn.lock",
];

#[derive(Debug, Clone, PartialEq)]
pub struct FoundFile {
    pub path: String,
    pub size: u64,
    /// Milliseconds since the Unix epoch, with the sub-millisecond part, like Node's `mtimeMs`.
    pub modified_ms: f64,
    pub created_ms: Option<i64>,
    /// Status-change time (`ctime`, milliseconds since the Unix epoch) on Unix platforms, used to
    /// notice in-place tag edits made by tools that preserve `mtime`.
    pub changed_ms: Option<f64>,
}

/// Filesystem creation time, not Unix ctime or the time of the scan.
pub fn file_created_ms(metadata: &fs::Metadata) -> Option<i64> {
    let created = metadata.created().ok()?;
    Some(match created.duration_since(UNIX_EPOCH) {
        Ok(age) => age.as_millis() as i64,
        Err(before) => -(before.duration().as_nanos().div_ceil(1_000_000) as i64),
    })
}

/// Returns a file's status-change time (`ctime`) in milliseconds since the Unix epoch on Unix
/// platforms, or `None` elsewhere.
pub fn file_changed_ms(metadata: &fs::Metadata) -> Option<f64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let secs = metadata.ctime();
        let nanos = metadata.ctime_nsec();
        (secs >= 0).then_some(secs as f64 * 1000.0 + nanos as f64 / 1e6)
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum WalkError {
    CodeFolder,
    ProjectFolder,
    Io {
        code: String,
        path: String,
        message: String,
    },
    Cancelled,
}

impl std::fmt::Display for WalkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WalkError::CodeFolder => {
                write!(
                    f,
                    "That looks like a code folder. Choose a dedicated music folder instead."
                )
            }
            WalkError::ProjectFolder => {
                write!(
                    f,
                    "That looks like a project folder. Choose a dedicated music folder instead."
                )
            }
            WalkError::Io {
                code,
                path,
                message,
            } => write!(f, "{code}: {message} ({path})"),
            WalkError::Cancelled => write!(f, "Scan cancelled"),
        }
    }
}

/// What the walk has produced since the last call to [`FolderWalker::next`].
#[derive(Debug, Default)]
pub struct WalkStep {
    pub files: Vec<FoundFile>,
    /// Directories fully read so far.
    pub directories: u64,
    pub done: bool,
}

struct Queue {
    pending: Vec<PathBuf>,
    /// Directories queued or being read.
    outstanding: usize,
}

struct Shared {
    queue: Mutex<Queue>,
    ready: Condvar,
    stop: AtomicBool,
    directories: AtomicU64,
    extensions: HashSet<String>,
    /// Folder names (lower-case) skipped wherever they are, as Settings › Library lists them.
    ignored: HashSet<String>,
}

enum Message {
    Files(Vec<FoundFile>),
    Failed(WalkError),
    Finished,
}

pub struct FolderWalker {
    shared: Arc<Shared>,
    receiver: Receiver<Message>,
    threads: Vec<thread::JoinHandle<()>>,
    finished: bool,
    error: Option<WalkError>,
}

impl FolderWalker {
    /// Starts walking `root`. `extensions` are lower-case and include the dot (".mp3").
    pub fn start(
        root: &Path,
        extensions: impl IntoIterator<Item = String>,
        threads: usize,
    ) -> Self {
        Self::start_ignoring(root, extensions, Vec::new(), threads)
    }

    /// Starts walking `root`, skipping every folder named one of `ignored` (any case).
    pub fn start_ignoring(
        root: &Path,
        extensions: impl IntoIterator<Item = String>,
        ignored: impl IntoIterator<Item = String>,
        threads: usize,
    ) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue {
                pending: vec![root.to_path_buf()],
                outstanding: 1,
            }),
            ready: Condvar::new(),
            stop: AtomicBool::new(false),
            directories: AtomicU64::new(0),
            extensions: extensions.into_iter().map(|e| e.to_lowercase()).collect(),
            ignored: ignored
                .into_iter()
                .map(|name| name.to_lowercase())
                .collect(),
        });
        let (sender, receiver) = crossbeam_channel::unbounded();
        let threads = (0..threads.max(1))
            .map(|index| {
                let shared = shared.clone();
                let sender = sender.clone();
                thread::Builder::new()
                    .name(format!("playhead-walk-{index}"))
                    .spawn(move || worker(shared, sender))
                    .expect("spawn folder walker thread")
            })
            .collect();
        Self {
            shared,
            receiver,
            threads,
            finished: false,
            error: None,
        }
    }

    /// Collects up to `max_files` found files, waiting at most `wait` for the first ones.
    pub fn next(&mut self, max_files: usize, wait: Duration) -> Result<WalkStep, WalkError> {
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        let mut step = WalkStep::default();
        let deadline = std::time::Instant::now() + wait;
        while !self.finished && step.files.len() < max_files {
            let message = if step.files.is_empty() {
                let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                match self.receiver.recv_timeout(remaining) {
                    Ok(message) => message,
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => Message::Finished,
                }
            } else {
                match self.receiver.try_recv() {
                    Ok(message) => message,
                    Err(_) => break,
                }
            };
            match message {
                Message::Files(files) => step.files.extend(files),
                Message::Failed(error) => {
                    self.stop();
                    self.error = Some(error.clone());
                    return Err(error);
                }
                Message::Finished => self.finished = true,
            }
        }
        step.directories = self.shared.directories.load(Ordering::Relaxed);
        // Every file is sent before the walk can finish, so nothing is left behind once finished.
        step.done = self.finished;
        Ok(step)
    }

    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.ready.notify_all();
        if self.error.is_none() && !self.finished {
            self.error = Some(WalkError::Cancelled);
        }
    }

    /// Walks to the end. Convenient for tests and callers without progress.
    pub fn collect_all(mut self) -> Result<(Vec<FoundFile>, u64), WalkError> {
        let mut files = Vec::new();
        loop {
            let step = self.next(usize::MAX, Duration::from_millis(250))?;
            files.extend(step.files);
            if step.done {
                return Ok((files, step.directories));
            }
        }
    }
}

impl Drop for FolderWalker {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.ready.notify_all();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

fn worker(shared: Arc<Shared>, sender: Sender<Message>) {
    loop {
        let directory = {
            let mut queue = shared.queue.lock();
            loop {
                if shared.stop.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(directory) = queue.pending.pop() {
                    break directory;
                }
                if queue.outstanding == 0 {
                    let _ = sender.send(Message::Finished);
                    shared.ready.notify_all();
                    return;
                }
                shared.ready.wait(&mut queue);
            }
        };

        match read_directory(&shared, &directory) {
            Ok((files, subdirectories)) => {
                if !files.is_empty() {
                    let _ = sender.send(Message::Files(files));
                }
                shared.directories.fetch_add(1, Ordering::Relaxed);
                let mut queue = shared.queue.lock();
                queue.outstanding += subdirectories.len();
                queue.pending.extend(subdirectories);
                queue.outstanding -= 1;
                drop(queue);
                shared.ready.notify_all();
            }
            Err(error) => {
                shared.stop.store(true, Ordering::Relaxed);
                shared.ready.notify_all();
                let _ = sender.send(Message::Failed(error));
                return;
            }
        }
    }
}

fn read_directory(
    shared: &Shared,
    directory: &Path,
) -> Result<(Vec<FoundFile>, Vec<PathBuf>), WalkError> {
    let io = |error: std::io::Error, path: &Path| WalkError::Io {
        code: io_error_code(&error).to_string(),
        path: path.to_string_lossy().into_owned(),
        message: error.to_string(),
    };
    let mut files = Vec::new();
    let mut subdirectories = Vec::new();
    let entries = retry_transient_io(&shared.stop, || fs::read_dir(directory))
        .map_err(|error| io(error, directory))?;
    for entry in entries {
        if shared.stop.load(Ordering::Relaxed) {
            return Err(WalkError::Cancelled);
        }
        let entry = entry.map_err(|error| io(error, directory))?;
        // Does not follow symlinks, like Node's Dirent.
        let file_type = entry
            .file_type()
            .map_err(|error| io(error, &entry.path()))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if file_type.is_dir() {
            if BLOCKED_DIRECTORY_NAMES.contains(&name.as_ref()) {
                return Err(WalkError::CodeFolder);
            }
            if !is_hidden_or_system_entry(&name)
                && !IGNORED_DIRECTORY_NAMES.contains(&name.as_ref())
                && !shared.ignored.contains(&name.to_lowercase())
            {
                subdirectories.push(entry.path());
            }
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        if BLOCKED_FILE_NAMES.contains(&name.as_ref()) {
            return Err(WalkError::ProjectFolder);
        }
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let Some(extension) = extension_of(&name) else {
            continue;
        };
        if !shared.extensions.contains(&extension) {
            continue;
        }
        let metadata = retry_transient_io(&shared.stop, || entry.metadata())
            .map_err(|error| io(error, &path))?;
        files.push(FoundFile {
            path: path.to_string_lossy().into_owned(),
            size: metadata.len(),
            modified_ms: metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                // The same arithmetic as Node's `mtimeMs`, so unchanged files compare equal.
                .map(|time| time.as_secs() as f64 * 1000.0 + f64::from(time.subsec_nanos()) / 1e6)
                .unwrap_or(0.0),
            created_ms: file_created_ms(&metadata),
            changed_ms: file_changed_ms(&metadata),
        });
    }
    Ok((files, subdirectories))
}

/// Retries transient SMB/NFS filesystem errors once after a short pause.
fn retry_transient_io<T>(
    stop: &AtomicBool,
    mut op: impl FnMut() -> std::io::Result<T>,
) -> std::io::Result<T> {
    match op() {
        Ok(value) => Ok(value),
        Err(error)
            if !stop.load(Ordering::Relaxed) && crate::playback_copy::is_retryable_io(&error) =>
        {
            thread::sleep(Duration::from_millis(150));
            op()
        }
        Err(error) => Err(error),
    }
}

/// Skips hidden Unix/macOS entries (including AppleDouble `._*` resource forks and `.Trashes`,
/// `.Spotlight-V100`, `.fseventsd`) plus Finder zip metadata folders (`__MACOSX`).
fn is_hidden_or_system_entry(name: &str) -> bool {
    name.starts_with('.') || name == "__MACOSX"
}

/// Node's `extname(...).toLowerCase()`: the last dot onwards, except for dotfiles such as ".mp3".
fn extension_of(name: &str) -> Option<String> {
    let index = name.rfind('.')?;
    if index == 0 || name == ".." {
        return None;
    }
    Some(name[index..].to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_tree(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("playhead-walk-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::create_dir_all(root.join("build")).unwrap();
        fs::write(root.join("one.MP3"), b"x").unwrap();
        fs::write(root.join("a/two.flac"), b"xy").unwrap();
        fs::write(root.join("a/b/three.wav"), b"xyz").unwrap();
        fs::write(root.join("a/cover.jpg"), b"jpg").unwrap();
        fs::write(root.join(".mp3"), b"hidden").unwrap();
        fs::write(root.join("build/skipped.mp3"), b"x").unwrap();
        root
    }

    fn extensions() -> Vec<String> {
        [".mp3", ".flac", ".wav"]
            .iter()
            .map(|e| e.to_string())
            .collect()
    }

    #[test]
    fn finds_audio_files_with_sizes() {
        let root = temp_tree("find");
        let (mut files, directories) = FolderWalker::start(&root, extensions(), 4)
            .collect_all()
            .unwrap();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let names: Vec<_> = files
            .iter()
            .map(|f| {
                f.path
                    .strip_prefix(root.to_str().unwrap())
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert_eq!(names, vec!["/a/b/three.wav", "/a/two.flac", "/one.MP3"]);
        assert_eq!(
            files.iter().map(|f| f.size).collect::<Vec<_>>(),
            vec![3, 2, 1]
        );
        assert!(files.iter().all(|f| f.modified_ms > 1.0e12));
        assert_eq!(directories, 3);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn skips_folders_named_in_settings_in_any_case() {
        let root = temp_tree("ignore");
        let (files, _) = FolderWalker::start_ignoring(&root, extensions(), ["B".to_string()], 2)
            .collect_all()
            .unwrap();
        let mut names: Vec<_> = files
            .iter()
            .map(|f| f.path.rsplit('/').next().unwrap().to_string())
            .collect();
        names.sort();
        assert_eq!(names, vec!["one.MP3", "two.flac"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_code_and_project_folders() {
        let root = temp_tree("code");
        fs::create_dir_all(root.join("a/node_modules")).unwrap();
        let error = FolderWalker::start(&root, extensions(), 2)
            .collect_all()
            .unwrap_err();
        assert_eq!(error, WalkError::CodeFolder);
        fs::remove_dir_all(root.join("a/node_modules")).unwrap();
        fs::write(root.join("a/b/package.json"), b"{}").unwrap();
        let error = FolderWalker::start(&root, extensions(), 2)
            .collect_all()
            .unwrap_err();
        assert_eq!(error, WalkError::ProjectFolder);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reports_a_missing_folder() {
        let error = FolderWalker::start(Path::new("/definitely/not/here"), extensions(), 1)
            .collect_all()
            .unwrap_err();
        assert!(matches!(error, WalkError::Io { ref code, .. } if code == "ENOENT"));
    }

    #[test]
    fn skips_appledouble_dotfiles_and_macos_metadata_folders() {
        let root = temp_tree("hidden");
        fs::create_dir_all(root.join(".Trashes")).unwrap();
        fs::create_dir_all(root.join(".Spotlight-V100")).unwrap();
        fs::create_dir_all(root.join("__MACOSX/a")).unwrap();
        fs::write(root.join("._003 John Coltrane Blue train.mp3"), b"appledouble").unwrap();
        fs::write(root.join("a/._two.flac"), b"appledouble").unwrap();
        fs::write(root.join("a/.hidden.wav"), b"hidden").unwrap();
        fs::write(root.join("..mp3"), b"hidden").unwrap();
        fs::write(root.join(".Trashes/deleted.mp3"), b"x").unwrap();
        fs::write(root.join(".Spotlight-V100/index.mp3"), b"x").unwrap();
        fs::write(root.join("__MACOSX/a/._two.flac"), b"x").unwrap();
        fs::write(root.join("__MACOSX/a/ghost.mp3"), b"x").unwrap();

        let (mut files, directories) = FolderWalker::start(&root, extensions(), 4)
            .collect_all()
            .unwrap();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let names: Vec<_> = files
            .iter()
            .map(|f| {
                f.path
                    .strip_prefix(root.to_str().unwrap())
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert_eq!(names, vec!["/a/b/three.wav", "/a/two.flac", "/one.MP3"]);
        assert_eq!(directories, 3);

        // Blocked hidden dirs like .git must still fail with CodeFolder instead of being ignored.
        fs::create_dir_all(root.join(".git")).unwrap();
        let error = FolderWalker::start(&root, extensions(), 2)
            .collect_all()
            .unwrap_err();
        assert_eq!(error, WalkError::CodeFolder);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scans_normal_files_inside_an_explicitly_chosen_hidden_root() {
        let root = std::env::temp_dir().join(format!(".playhead-hidden-root-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("real.mp3"), b"ok").unwrap();
        fs::write(root.join("._real.mp3"), b"junk").unwrap();
        let (files, _) = FolderWalker::start(&root, extensions(), 2)
            .collect_all()
            .unwrap();
        assert_eq!(files.len(), 1);
        assert!(files[0].path.ends_with("/real.mp3"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn matches_node_extname() {
        assert_eq!(extension_of("a.MP3").as_deref(), Some(".mp3"));
        assert_eq!(extension_of(".mp3"), None);
        assert_eq!(extension_of("..mp3").as_deref(), Some(".mp3"));
        assert_eq!(extension_of("noext"), None);
        assert_eq!(extension_of("x.tar.flac").as_deref(), Some(".flac"));
    }
}
