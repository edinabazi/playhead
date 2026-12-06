//! Single-instance lock and `playhead://` argv forwarding for Windows and Linux.
//!
//! macOS enforces single-instance launch and delivers `open-url` events via LaunchServices
//! automatically. On Windows and Linux, clicking Playhead a second time or handling a
//! `playhead://` OAuth redirect spawns a second process; this module hands the URL and a reveal
//! signal to the running instance over an authenticated loopback TCP socket and exits immediately.

#[cfg(not(target_os = "macos"))]
use std::fs;
#[cfg(not(target_os = "macos"))]
use std::io::{BufRead, BufReader, Write};
#[cfg(not(target_os = "macos"))]
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
#[cfg(not(target_os = "macos"))]
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures::channel::mpsc;

pub struct SingleInstanceGuard {
    #[cfg(not(target_os = "macos"))]
    lock_path: std::path::PathBuf,
    pub reveal_rx: mpsc::UnboundedReceiver<()>,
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
    let lock_path = data_dir.join("instance.lock");
    let existing = fs::read_to_string(&lock_path).ok().and_then(|raw| {
        let (port_str, token) = raw.trim().split_once(' ')?;
        Some((port_str.parse::<u16>().ok()?, token.to_string()))
    });
    if let Some((port, token)) = existing {
        if notify_existing(port, &token, deep_link.as_deref()) {
            return None;
        }
    }

    if let Some(url) = deep_link {
        super::deep_link::push_urls(vec![url]);
    }

    let _ = fs::create_dir_all(data_dir);
    let (tx, rx) = mpsc::unbounded();
    let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
        return Some(SingleInstanceGuard {
            lock_path,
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
                    let url = parts.next().filter(|s| s.starts_with("playhead://"));
                    if got_token == token {
                        if let Some(url) = url {
                            super::deep_link::push_urls(vec![url.to_string()]);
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
        reveal_rx: rx,
    })
}

#[cfg(not(target_os = "macos"))]
fn notify_existing(port: u16, token: &str, url: Option<&str>) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(250)) else {
        return false;
    };
    allow_foreground_handoff();
    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
    let payload = match url {
        Some(u) => format!("{token}\t{u}\n"),
        None => format!("{token}\n"),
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
