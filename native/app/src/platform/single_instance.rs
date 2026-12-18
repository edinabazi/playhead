//! Single-instance lock and argv forwarding (`playhead://` links and opened audio files) for
//! Windows and Linux.
//!
//! macOS enforces single-instance launch and delivers `openURLs:` events via LaunchServices
//! automatically. On Windows and Linux, clicking Playhead a second time, opening an associated
//! audio file in Explorer/file manager, or handling a `playhead://` OAuth redirect spawns a second
//! process; this module hands the URL/files and a reveal signal to the running instance over an
//! authenticated loopback TCP socket and exits immediately.
//!
//! Which launch becomes the running instance is decided by an exclusive lock on `instance.guard`
//! that the winner holds until it exits. Explorer starts one process per selected file, all at
//! once: without the lock, each would find nobody listening yet and open its own window.

#[cfg(any(not(target_os = "macos"), test))]
use std::fs;
#[cfg(not(target_os = "macos"))]
use std::io::{BufRead, BufReader, Write};
#[cfg(not(target_os = "macos"))]
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
#[cfg(any(not(target_os = "macos"), test))]
use std::time::{Duration, Instant};
#[cfg(not(target_os = "macos"))]
use std::time::{SystemTime, UNIX_EPOCH};

use futures::channel::mpsc;

/// How long a launch that lost the startup lock keeps trying to reach the one that won it. The
/// winner listens within milliseconds of taking the lock, so this only runs out when something
/// is wrong with it.
#[cfg(not(target_os = "macos"))]
const HANDOFF_WAIT: Duration = Duration::from_secs(3);
#[cfg(any(not(target_os = "macos"), test))]
const HANDOFF_RETRY: Duration = Duration::from_millis(50);

pub struct SingleInstanceGuard {
    #[cfg(not(target_os = "macos"))]
    lock_path: std::path::PathBuf,
    /// Held for as long as this is the running instance; the OS releases it if the process dies.
    #[cfg(not(target_os = "macos"))]
    _startup_lock: Option<fs::File>,
    pub reveal_rx: mpsc::UnboundedReceiver<()>,
}

/// What taking the startup lock came to.
#[cfg(any(not(target_os = "macos"), test))]
enum StartupLock {
    /// This launch holds it: no other launch can become the running instance meanwhile.
    // macOS builds this only for the tests, which hold the file without reading it.
    Held(#[cfg_attr(target_os = "macos", allow(dead_code))] fs::File),
    /// Another launch holds it: that one is the running instance, or is about to be.
    Busy,
    /// It could not be taken at all (a filesystem without locks, a read-only folder). The launch
    /// goes on without it, as every launch did before the lock existed.
    Unavailable,
}

#[cfg(any(not(target_os = "macos"), test))]
fn take_startup_lock(data_dir: &Path) -> StartupLock {
    let _ = fs::create_dir_all(data_dir);
    let file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(data_dir.join("instance.guard"));
    let file = match file {
        Ok(file) => file,
        Err(error) => {
            log::warn!("could not open the startup lock: {error}");
            return StartupLock::Unavailable;
        }
    };
    match file.try_lock() {
        Ok(()) => StartupLock::Held(file),
        Err(fs::TryLockError::WouldBlock) => StartupLock::Busy,
        Err(fs::TryLockError::Error(error)) => {
            log::warn!("could not take the startup lock: {error}");
            StartupLock::Unavailable
        }
    }
}

/// The port and token the running instance wrote to `lock_path`, if the file holds them.
#[cfg(any(not(target_os = "macos"), test))]
fn read_instance(lock_path: &Path) -> Option<(u16, String)> {
    let raw = fs::read_to_string(lock_path).ok()?;
    let (port, token) = raw.trim().split_once(' ')?;
    Some((port.parse().ok()?, token.to_string()))
}

/// Asks the instance named in `lock_path` until it answers or `wait` runs out. The file is read
/// again on every try: the launch that just won the startup lock has not written it yet, and
/// until it does the file may be missing or left over from an instance that crashed.
#[cfg(any(not(target_os = "macos"), test))]
fn hand_off(lock_path: &Path, wait: Duration, mut notify: impl FnMut(u16, &str) -> bool) -> bool {
    let deadline = Instant::now() + wait;
    loop {
        if read_instance(lock_path).is_some_and(|(port, token)| notify(port, &token)) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(HANDOFF_RETRY);
    }
}

#[cfg(not(target_os = "macos"))]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.lock_path);
    }
}

/// Acquires the single-instance lock for `data_dir`.
///
/// Returns `Some(guard)` if this process is the primary instance, or `None` if an existing
/// instance was notified (and this process should exit immediately).
pub fn acquire(data_dir: &Path) -> Option<SingleInstanceGuard> {
    #[cfg(target_os = "macos")]
    {
        let _ = data_dir;
        let files = super::open_files::argv_audio_files();
        if !files.is_empty() {
            super::open_files::push_paths(files);
        }
        let (_tx, rx) = mpsc::unbounded();
        Some(SingleInstanceGuard { reveal_rx: rx })
    }
    #[cfg(not(target_os = "macos"))]
    {
        acquire_non_macos(data_dir)
    }
}

/// Extracts any `playhead://` deep-link URL passed on the command line (Windows/Linux).
#[cfg(not(target_os = "macos"))]
pub fn argv_deep_link() -> Option<String> {
    // `args` panics on an argument that isn't valid Unicode, such as a file path a shortcut
    // passes along; those can't be links anyway.
    std::env::args_os()
        .skip(1)
        .filter_map(|arg| arg.into_string().ok())
        .find(|arg| arg.starts_with("playhead://"))
}

#[cfg(not(target_os = "macos"))]
fn acquire_non_macos(data_dir: &Path) -> Option<SingleInstanceGuard> {
    let deep_link = argv_deep_link();
    let audio_files = super::open_files::argv_audio_files();
    let lock_path = data_dir.join("instance.lock");
    let notify = |port: u16, token: &str| {
        notify_existing(port, token, deep_link.as_deref(), &audio_files)
    };
    let startup_lock = match take_startup_lock(data_dir) {
        StartupLock::Busy => {
            if hand_off(&lock_path, HANDOFF_WAIT, notify) {
                return None;
            }
            log::warn!("another Playhead holds the startup lock but did not answer; starting anyway");
            None
        }
        // No other launch is starting. One check is still due: a Playhead from before the
        // startup lock existed may be running (mid-update), and it answers the same way.
        lock => {
            if read_instance(&lock_path).is_some_and(|(port, token)| notify(port, &token)) {
                return None;
            }
            match lock {
                StartupLock::Held(file) => Some(file),
                _ => None,
            }
        }
    };

    if let Some(url) = deep_link {
        super::deep_link::push_urls(vec![url]);
    }
    if !audio_files.is_empty() {
        super::open_files::push_paths(audio_files);
    }

    let _ = fs::create_dir_all(data_dir);
    let (tx, rx) = mpsc::unbounded();
    let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
        return Some(SingleInstanceGuard {
            lock_path,
            _startup_lock: startup_lock,
            reveal_rx: rx,
        });
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let token = make_token();
    let _ = fs::write(&lock_path, format!("{port} {token}\n"));

    std::thread::Builder::new()
        .name("playhead-single-instance".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                if reader.read_line(&mut line).is_ok() {
                    let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
                    let mut parts = trimmed.splitn(2, '\t');
                    let got_token = parts.next().unwrap_or("");
                    let payload = parts.next();
                    if got_token == token {
                        if let Some(payload) = payload {
                            if payload.starts_with("playhead://") {
                                super::deep_link::push_urls(vec![payload.to_string()]);
                            } else if let Some(json) = payload.strip_prefix("FILES\t") {
                                if let Ok(paths) = serde_json::from_str::<Vec<String>>(json) {
                                    super::open_files::push_paths(
                                        paths.into_iter().map(std::path::PathBuf::from).collect(),
                                    );
                                }
                            }
                        }
                        let _ = tx.unbounded_send(());
                        let mut writer = reader.into_inner();
                        let _ = writer.write_all(b"OK\n");
                    }
                }
            }
        })
        .ok();

    Some(SingleInstanceGuard {
        lock_path,
        _startup_lock: startup_lock,
        reveal_rx: rx,
    })
}

#[cfg(not(target_os = "macos"))]
fn notify_existing(
    port: u16,
    token: &str,
    url: Option<&str>,
    files: &[std::path::PathBuf],
) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(250)) else {
        return false;
    };
    allow_foreground_handoff();
    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
    let payload = if let Some(u) = url {
        format!("{token}\t{u}\n")
    } else if !files.is_empty() {
        let strings: Vec<String> = files
            .iter()
            .filter_map(|p| p.to_str().map(str::to_string))
            .collect();
        match serde_json::to_string(&strings) {
            Ok(json) => format!("{token}\tFILES\t{json}\n"),
            Err(_) => format!("{token}\n"),
        }
    } else {
        format!("{token}\n")
    };
    if stream.write_all(payload.as_bytes()).is_err() {
        return false;
    }
    let mut reader = BufReader::new(stream);
    let mut reply = String::new();
    reader.read_line(&mut reply).is_ok() && reply.trim() == "OK"
}

/// Windows lets only the process the user just interacted with bring a window to the front; the
/// running instance asking for itself would only flash its taskbar button. This launch is that
/// process (the user started it, or a browser handed it a `playhead://` link), so it passes the
/// right on before asking the running instance to reveal its window.
#[cfg(target_os = "windows")]
fn allow_foreground_handoff() {
    use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
    // SAFETY: no pointers involved; failure only means the window may not come to the front.
    if let Err(error) = unsafe { AllowSetForegroundWindow(ASFW_ANY) } {
        log::debug!("AllowSetForegroundWindow failed: {error}");
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn allow_foreground_handoff() {}

#[cfg(not(target_os = "macos"))]
fn make_token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut h = RandomState::new().build_hasher();
    h.write_u64(nanos);
    h.write_u32(std::process::id());
    format!("{:016x}{:08x}", h.finish(), std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "playhead-single-instance-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn only_one_launch_holds_the_startup_lock_at_a_time() {
        let dir = scratch_dir("lock");
        let first = take_startup_lock(&dir);
        assert!(matches!(first, StartupLock::Held(_)));
        // A second launch opens the file itself, as another process would.
        assert!(matches!(take_startup_lock(&dir), StartupLock::Busy));
        assert!(matches!(take_startup_lock(&dir), StartupLock::Busy));
        // The winner exiting (or crashing) frees it for the next launch.
        drop(first);
        assert!(matches!(take_startup_lock(&dir), StartupLock::Held(_)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn many_launches_at_once_elect_exactly_one() {
        let dir = scratch_dir("race");
        let start = std::sync::Arc::new(std::sync::Barrier::new(12));
        let hold = std::sync::Arc::new(std::sync::Barrier::new(12));
        let launches: Vec<_> = (0..12)
            .map(|_| {
                let (dir, start, hold) = (dir.clone(), start.clone(), hold.clone());
                std::thread::spawn(move || {
                    start.wait();
                    let lock = take_startup_lock(&dir);
                    // Every launch keeps what it got until all have tried.
                    hold.wait();
                    matches!(lock, StartupLock::Held(_))
                })
            })
            .collect();
        let winners = launches
            .into_iter()
            .filter_map(|launch| launch.join().ok())
            .filter(|held| *held)
            .count();
        assert_eq!(winners, 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_losing_launch_waits_for_the_winner_to_start_listening() {
        let dir = scratch_dir("handoff");
        fs::create_dir_all(&dir).unwrap();
        let lock_path = dir.join("instance.lock");
        // Left over from an instance that crashed: nobody answers on this port.
        fs::write(&lock_path, "1 stale\n").unwrap();
        let mut asked = Vec::new();
        let handed = hand_off(&lock_path, Duration::from_secs(5), |port, token| {
            asked.push((port, token.to_string()));
            // The winner writes its own port and token a moment later.
            if asked.len() == 2 {
                fs::write(&lock_path, "4242 fresh\n").unwrap();
            }
            token == "fresh"
        });
        assert!(handed);
        assert_eq!(asked.first(), Some(&(1, "stale".to_string())));
        assert_eq!(asked.last(), Some(&(4242, "fresh".to_string())));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_losing_launch_gives_up_when_nobody_answers() {
        let dir = scratch_dir("silent");
        fs::create_dir_all(&dir).unwrap();
        let lock_path = dir.join("instance.lock");
        // No file yet, then a half-written one: neither names an instance to ask.
        let mut asked = 0;
        assert!(!hand_off(&lock_path, Duration::from_millis(120), |_, _| {
            asked += 1;
            false
        }));
        assert_eq!(asked, 0);
        fs::write(&lock_path, "not-a-port").unwrap();
        assert!(read_instance(&lock_path).is_none());
        fs::write(&lock_path, "5000 token\n").unwrap();
        assert!(!hand_off(&lock_path, Duration::from_millis(120), |_, _| {
            asked += 1;
            false
        }));
        assert!(asked >= 2);
        let _ = fs::remove_dir_all(&dir);
    }
}
