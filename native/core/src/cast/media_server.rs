//! Ephemeral LAN HTTP/1.1 media server for casting local tracks to DLNA/UPnP and AirPlay devices.
//!
//! Serves only the currently active track behind a per-track random token, with proper MIME types,
//! `Accept-Ranges: bytes`, `206 Partial Content`, `HEAD`, and DLNA streaming headers.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use parking_lot::RwLock;

use crate::error::{CoreError, Result};

static TOKEN_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
struct ServedFile {
    token: String,
    path: PathBuf,
    mime: String,
}

pub struct MediaServer {
    port: u16,
    served: Arc<RwLock<Option<ServedFile>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl MediaServer {
    /// Starts an HTTP media server on an ephemeral local port bound to all interfaces (`0.0.0.0`).
    pub fn start() -> Result<Self> {
        let listener = TcpListener::bind(("0.0.0.0", 0))
            .map_err(|e| CoreError::Other(format!("Could not start cast media server: {e}")))?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let served: Arc<RwLock<Option<ServedFile>>> = Arc::new(RwLock::new(None));
        let stop = Arc::new(AtomicBool::new(false));

        let srv_served = served.clone();
        let srv_stop = stop.clone();
        let thread = thread::Builder::new()
            .name("playhead-cast-http".into())
            .spawn(move || accept_loop(listener, srv_served, srv_stop))
            .map_err(|e| CoreError::Other(e.to_string()))?;

        Ok(Self {
            port,
            served,
            stop,
            thread: Some(thread),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Exposes `path` on the media server and returns the URL reachable from `target_host`
    /// (plus the resolved MIME type).
    pub fn publish(&self, path: &Path, target_host: &str) -> Result<(String, String)> {
        if !path.is_file() {
            return Err(CoreError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "Audio file not found for casting",
            )));
        }
        let mime = mime_for_path(path).to_string();
        let token = format!(
            "{:x}{:x}",
            std::process::id(),
            TOKEN_SEQ.fetch_add(1, Ordering::Relaxed)
        );
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{}", e.to_ascii_lowercase()))
            .unwrap_or_default();
        *self.served.write() = Some(ServedFile {
            token: token.clone(),
            path: path.to_path_buf(),
            mime: mime.clone(),
        });
        let ip = local_ipv4_for(target_host).unwrap_or(Ipv4Addr::LOCALHOST);
        let url = format!("http://{ip}:{}/media/{token}/track{ext}", self.port);
        Ok((url, mime))
    }

    /// Stops serving any file (future requests receive 404).
    pub fn clear(&self) {
        *self.served.write() = None;
    }
}

impl Drop for MediaServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Nudge listener if needed and join promptly.
        let _ = TcpStream::connect_timeout(
            &SocketAddr::from((Ipv4Addr::LOCALHOST, self.port)),
            Duration::from_millis(50),
        );
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

/// Determines which local IPv4 address routes toward `target_host` (loopback stays `127.0.0.1`).
pub fn local_ipv4_for(target_host: &str) -> Option<Ipv4Addr> {
    if target_host == "127.0.0.1" || target_host.eq_ignore_ascii_case("localhost") {
        return Some(Ipv4Addr::LOCALHOST);
    }
    let socket = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    let probe = if target_host.parse::<Ipv4Addr>().is_ok() {
        format!("{target_host}:80")
    } else {
        "8.8.8.8:80".to_string()
    };
    socket.connect(probe).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    }
}

pub fn mime_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp3") => "audio/mpeg",
        Some("flac") => "audio/flac",
        Some("wav") => "audio/wav",
        Some("aif" | "aiff") => "audio/aiff",
        Some("m4a" | "mp4") => "audio/mp4",
        Some("aac") => "audio/aac",
        Some("ogg" | "opus") => "audio/ogg",
        _ => "application/octet-stream",
    }
}

fn accept_loop(listener: TcpListener, served: Arc<RwLock<Option<ServedFile>>>, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                let served = served.clone();
                thread::spawn(move || handle_client(stream, &served));
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => break,
        }
    }
}

fn handle_client(mut stream: TcpStream, served: &RwLock<Option<ServedFile>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let mut buf = [0u8; 4096];
    let Ok(n) = stream.read(&mut buf) else {
        return;
    };
    if n == 0 {
        return;
    }
    let req = String::from_utf8_lossy(&buf[..n]);
    let mut lines = req.lines();
    let Some(first_line) = lines.next() else {
        return;
    };
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    if method != "GET" && method != "HEAD" {
        let _ = stream.write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n");
        return;
    }

    let current = served.read().clone();
    let Some(file_entry) = current else {
        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        return;
    };
    let expected_prefix = format!("/media/{}/", file_entry.token);
    if !target.starts_with(&expected_prefix) {
        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        return;
    }

    let Ok(mut file) = File::open(&file_entry.path) else {
        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        return;
    };
    let Ok(meta) = file.metadata() else {
        return;
    };
    let total = meta.len();
    let range_header = lines
        .find(|line| line.to_ascii_lowercase().starts_with("range:"))
        .and_then(|line| line.split_once(':'))
        .map(|(_, val)| val.trim());

    let (status, start, end) = match range_header.and_then(|h| parse_range(h, total)) {
        Some((s, e)) => ("206 Partial Content", s, e),
        None => ("200 OK", 0, total.saturating_sub(1)),
    };
    let content_len = if total == 0 { 0 } else { end - start + 1 };

    let mut headers = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {}\r\n\
         Accept-Ranges: bytes\r\n\
         Content-Length: {content_len}\r\n\
         transferMode.dlna.org: Streaming\r\n\
         contentFeatures.dlna.org: DLNA.ORG_OP=01;DLNA.ORG_FLAGS=01700000000000000000000000000000\r\n\
         Connection: close\r\n",
        file_entry.mime
    );
    if status.starts_with("206") {
        headers.push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n"));
    }
    headers.push_str("\r\n");
    if stream.write_all(headers.as_bytes()).is_err() || method == "HEAD" || content_len == 0 {
        return;
    }
    if file.seek(SeekFrom::Start(start)).is_err() {
        return;
    }
    let mut remaining = content_len;
    let mut chunk = [0u8; 64 * 1024];
    while remaining > 0 {
        let want = (remaining as usize).min(chunk.len());
        match file.read(&mut chunk[..want]) {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                if stream.write_all(&chunk[..read]).is_err() {
                    break;
                }
                remaining -= read as u64;
            }
        }
    }
}

fn parse_range(header: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = header.strip_prefix("bytes=")?;
    if spec.contains(',') {
        return None;
    }
    let (start_str, end_str) = spec.split_once('-')?;
    if start_str.is_empty() {
        let suffix: u64 = end_str.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        return Some((total.saturating_sub(suffix), total - 1));
    }
    let start: u64 = start_str.parse().ok()?;
    if start >= total {
        return None;
    }
    let end = if end_str.is_empty() {
        total - 1
    } else {
        end_str.parse::<u64>().ok()?.min(total - 1)
    };
    (start <= end).then_some((start, end))
}
