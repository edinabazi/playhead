//! Temporary local staging copies for tracks on flaky network or external drives (SMB/NFS/USB).
//!
//! Mirrors Electron's `PlaybackCopies`: when direct playback fails, the track is streamed into a
//! bounded temp directory (up to 2 tracks and 512 MiB, always keeping the newly prepared track),
//! retrying transient I/O errors and verifying size + mtime did not change mid-copy. Copies are
//! reused while unchanged and removed on dispose/drop.

use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;

use crate::tags::io_error_code;

pub const DEFAULT_MAX_BYTES: u64 = 512 * 1024 * 1024;
const MAX_ENTRIES: usize = 2;
const COPY_CHUNK: usize = 64 * 1024;
const RETRY_DELAY: Duration = Duration::from_millis(150);
const MAX_RETRIES: usize = 2;

static COPY_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
pub enum PlaybackCopyError {
    Cancelled,
    Io { code: String, message: String },
}

impl std::fmt::Display for PlaybackCopyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => write!(f, "Cancelled"),
            Self::Io { code, message } => write!(f, "{code}: {message}"),
        }
    }
}

impl std::error::Error for PlaybackCopyError {}

/// Returns true for transient I/O errors common on SMB/NFS/external mounts.
pub fn is_retryable_io(error: &io::Error) -> bool {
    if matches!(
        error.kind(),
        ErrorKind::TimedOut
            | ErrorKind::Interrupted
            | ErrorKind::WouldBlock
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::BrokenPipe
            | ErrorKind::NotConnected
            | ErrorKind::ResourceBusy
    ) {
        return true;
    }
    #[cfg(unix)]
    if let Some(raw) = error.raw_os_error() {
        // EIO (5), EAGAIN (35/11), EBUSY (16), ENOTCONN (57/107), ETIMEDOUT (60/110), ESTALE (70/116)
        if matches!(raw, 5 | 11 | 16 | 35 | 57 | 60 | 70 | 107 | 110 | 116) {
            return true;
        }
    }
    false
}

/// Runs `op` and retries up to `MAX_RETRIES` times on transient network/filesystem errors.
pub fn retry_io<T>(
    cancel: &AtomicBool,
    mut op: impl FnMut() -> io::Result<T>,
) -> Result<T, PlaybackCopyError> {
    let mut attempt = 0usize;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(PlaybackCopyError::Cancelled);
        }
        match op() {
            Ok(value) => return Ok(value),
            Err(error) if attempt < MAX_RETRIES && is_retryable_io(&error) => {
                attempt += 1;
                thread::sleep(RETRY_DELAY * attempt as u32);
            }
            Err(error) => {
                return Err(PlaybackCopyError::Io {
                    code: io_error_code(&error).to_string(),
                    message: error.to_string(),
                });
            }
        }
    }
}

#[derive(Clone, Debug)]
struct CachedCopy {
    source: PathBuf,
    path: PathBuf,
    size: u64,
    mtime_ms: u64,
}

#[derive(Default)]
struct State {
    directory: Option<PathBuf>,
    /// LRU order: oldest at front, most recently used at back.
    entries: VecDeque<CachedCopy>,
}

pub struct PlaybackCopies {
    parent: PathBuf,
    max_bytes: u64,
    state: Mutex<State>,
}

impl PlaybackCopies {
    pub fn new(parent: PathBuf) -> Self {
        Self::with_limit(parent, DEFAULT_MAX_BYTES)
    }

    pub fn with_limit(parent: PathBuf, max_bytes: u64) -> Self {
        Self {
            parent,
            max_bytes,
            state: Mutex::new(State::default()),
        }
    }

    /// Prepares (or reuses) a local temporary copy of `source` for reliable playback.
    pub fn prepare(&self, source: &Path, cancel: &AtomicBool) -> Result<PathBuf, PlaybackCopyError> {
        let before = retry_io(cancel, || fs::metadata(source))?;
        if !before.is_file() {
            return Err(PlaybackCopyError::Io {
                code: "ENOENT".into(),
                message: "Not an audio file".into(),
            });
        }
        let size = before.len();
        let mtime_ms = mtime_millis(&before);

        // Reuse an unchanged copy if it is still on disk.
        let replaced_old = {
            let mut state = self.state.lock();
            if let Some(pos) = state.entries.iter().position(|e| e.source == source) {
                let entry = state.entries[pos].clone();
                if entry.size == size && entry.mtime_ms == mtime_ms && entry.path.is_file() {
                    if let Some(item) = state.entries.remove(pos) {
                        state.entries.push_back(item);
                    }
                    return Ok(entry.path);
                }
                state.entries.remove(pos).map(|e| e.path)
            } else {
                None
            }
        };

        let directory = self.ensure_directory()?;
        let ext = source
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        let destination = directory.join(format!(
            "copy-{}-{}{ext}",
            std::process::id(),
            COPY_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));

        let copied = retry_io(cancel, || {
            stream_copy(source, &destination, cancel)?;
            let after = fs::metadata(source)?;
            let copy_meta = fs::metadata(&destination)?;
            if copy_meta.len() != size || after.len() != size || mtime_millis(&after) != mtime_ms {
                return Err(io::Error::other(
                    "Audio file changed or became unavailable while copying",
                ));
            }
            Ok(())
        });

        if let Err(error) = copied {
            let _ = fs::remove_file(&destination);
            return Err(error);
        }

        if let Some(old_path) = replaced_old {
            let _ = fs::remove_file(old_path);
        }

        let mut evicted = Vec::new();
        {
            let mut state = self.state.lock();
            state.entries.retain(|e| e.source != source);
            state.entries.push_back(CachedCopy {
                source: source.to_path_buf(),
                path: destination.clone(),
                size,
                mtime_ms,
            });
            let mut total_bytes: u64 = state.entries.iter().map(|e| e.size).sum();
            // Keep at most MAX_ENTRIES and max_bytes, never evicting the newly prepared track.
            while state.entries.len() > 1
                && (state.entries.len() > MAX_ENTRIES || total_bytes > self.max_bytes)
            {
                if let Some(oldest) = state.entries.pop_front() {
                    total_bytes = total_bytes.saturating_sub(oldest.size);
                    evicted.push(oldest.path);
                }
            }
        }
        for path in evicted {
            let _ = fs::remove_file(path);
        }

        Ok(destination)
    }

    /// Removes the staging directory and all temporary copies.
    pub fn dispose(&self) {
        let dir = {
            let mut state = self.state.lock();
            state.entries.clear();
            state.directory.take()
        };
        if let Some(dir) = dir {
            let _ = fs::remove_dir_all(dir);
        }
    }

    fn ensure_directory(&self) -> Result<PathBuf, PlaybackCopyError> {
        let mut state = self.state.lock();
        if let Some(dir) = &state.directory {
            if dir.is_dir() {
                return Ok(dir.clone());
            }
        }
        fs::create_dir_all(&self.parent).map_err(|error| PlaybackCopyError::Io {
            code: io_error_code(&error).into(),
            message: error.to_string(),
        })?;
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = self.parent.join(format!(
            "playhead-playback-{}-{unique}-{}",
            std::process::id(),
            COPY_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).map_err(|error| PlaybackCopyError::Io {
            code: io_error_code(&error).into(),
            message: error.to_string(),
        })?;
        state.directory = Some(dir.clone());
        Ok(dir)
    }
}

impl Drop for PlaybackCopies {
    fn drop(&mut self) {
        self.dispose();
    }
}

fn stream_copy(source: &Path, destination: &Path, cancel: &AtomicBool) -> io::Result<()> {
    let mut reader = File::open(source)?;
    let mut writer = create_private_file(destination)?;
    let mut buf = vec![0u8; COPY_CHUNK];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(ErrorKind::Interrupted, "Cancelled"));
        }
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n])?;
    }
    writer.flush()
}

fn create_private_file(path: &Path) -> io::Result<File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
    }
    #[cfg(not(unix))]
    {
        File::create(path)
    }
}

fn mtime_millis(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "playhead-copy-test-{label}-{}-{}",
            std::process::id(),
            COPY_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reuses_unchanged_copy_and_refreshes_when_modified() {
        let root = temp_root("reuse");
        let src = root.join("track.flac");
        fs::write(&src, b"audio-v1").unwrap();
        let copies = PlaybackCopies::new(root.join("staging"));
        let cancel = AtomicBool::new(false);

        let first = copies.prepare(&src, &cancel).unwrap();
        let second = copies.prepare(&src, &cancel).unwrap();
        assert_eq!(first, second);
        assert_eq!(fs::read(&first).unwrap(), b"audio-v1");

        // Modifying the file invalidates the cached copy.
        fs::write(&src, b"audio-v2-longer").unwrap();
        let third = copies.prepare(&src, &cancel).unwrap();
        assert_ne!(first, third);
        assert!(!first.exists());
        assert_eq!(fs::read(&third).unwrap(), b"audio-v2-longer");

        copies.dispose();
        assert!(!third.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn enforces_entry_and_byte_limits_while_keeping_oversized_track() {
        let root = temp_root("limits");
        let a = root.join("a.mp3");
        let b = root.join("b.mp3");
        let c = root.join("c.mp3");
        fs::write(&a, vec![1u8; 6]).unwrap();
        fs::write(&b, vec![2u8; 6]).unwrap();
        fs::write(&c, vec![3u8; 20]).unwrap();

        let copies = PlaybackCopies::with_limit(root.join("staging"), 10);
        let cancel = AtomicBool::new(false);

        let copy_a = copies.prepare(&a, &cancel).unwrap();
        assert!(copy_a.is_file());
        // Adding b pushes total to 12 > 10, so a is evicted.
        let copy_b = copies.prepare(&b, &cancel).unwrap();
        assert!(!copy_a.exists());
        assert!(copy_b.is_file());
        // Oversized c (20 > 10) evicts b but keeps c itself.
        let copy_c = copies.prepare(&c, &cancel).unwrap();
        assert!(!copy_b.exists());
        assert!(copy_c.is_file());

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn retries_transient_io_errors_and_respects_cancel() {
        let cancel = AtomicBool::new(false);
        let mut attempts = 0;
        let result = retry_io(&cancel, || {
            attempts += 1;
            if attempts < 2 {
                Err(io::Error::new(ErrorKind::TimedOut, "SMB timeout"))
            } else {
                Ok(42)
            }
        })
        .unwrap();
        assert_eq!(result, 42);
        assert_eq!(attempts, 2);

        cancel.store(true, Ordering::Relaxed);
        let err = retry_io(&cancel, || Ok::<(), io::Error>(())).unwrap_err();
        assert!(matches!(err, PlaybackCopyError::Cancelled));
    }
}
