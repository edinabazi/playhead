//! Routes audio files opened from the OS (File Explorer double-click / "Open with", Finder
//! double-click / "Open With", Linux file managers, or CLI arguments) into `PlaybackStore`.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};

/// Audio file extensions Playhead opens directly from the OS (matching the default library formats).
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "aac", "aif", "aiff", "dff", "dsf", "flac", "m4a", "mp3", "ogg", "opus", "wav",
];

struct Channel {
    tx: UnboundedSender<Vec<PathBuf>>,
    rx: Mutex<Option<UnboundedReceiver<Vec<PathBuf>>>>,
    pending: AtomicBool,
}

fn channel() -> &'static Channel {
    static CHANNEL: OnceLock<Channel> = OnceLock::new();
    CHANNEL.get_or_init(|| {
        let (tx, rx) = unbounded();
        Channel {
            tx,
            rx: Mutex::new(Some(rx)),
            pending: AtomicBool::new(false),
        }
    })
}

/// Whether `path` has an audio extension Playhead can open and play.
pub fn is_supported_audio_path(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    SUPPORTED_EXTENSIONS
        .iter()
        .any(|supported| ext.eq_ignore_ascii_case(supported))
}

/// Parses one OS command-line argument (either a raw file path or a `file://` URI) into a
/// supported audio file path. Relative paths are resolved against the caller's current working
/// directory so forwarding them to an already-running instance uses the right folder. Ignores
/// flags, `playhead://` URLs, and non-audio files.
pub fn parse_audio_arg(arg: &OsStr) -> Option<PathBuf> {
    if let Some(text) = arg.to_str() {
        if text.starts_with('-') || text.starts_with("playhead://") {
            return None;
        }
        if let Some(path) = parse_file_url(text) {
            return is_supported_audio_path(&path).then_some(path);
        }
    }
    let path = PathBuf::from(arg);
    if !is_supported_audio_path(&path) {
        return None;
    }
    if path.is_relative() {
        if let Ok(cwd) = std::env::current_dir() {
            return Some(cwd.join(path));
        }
    }
    Some(path)
}

/// Collects all supported audio file paths passed on the current process's command line.
pub fn argv_audio_files() -> Vec<PathBuf> {
    std::env::args_os()
        .skip(1)
        .filter_map(|arg| parse_audio_arg(&arg))
        .collect()
}

/// Decodes a `file://` URL (as delivered by macOS `application:openURLs:` or Linux `%U`) into a
/// filesystem `PathBuf`.
pub fn parse_file_url(raw: &str) -> Option<PathBuf> {
    let rest = raw
        .strip_prefix("file://")
        .or_else(|| raw.strip_prefix("FILE://"))?;
    let (host, path_part) = if let Some(after_localhost) = rest
        .strip_prefix("localhost/")
        .or_else(|| rest.strip_prefix("LOCALHOST/"))
    {
        ("", format!("/{after_localhost}"))
    } else if rest.starts_with('/') {
        ("", rest.to_string())
    } else {
        // UNC / network host (`file://server/share/track.flac`)
        let (h, p) = rest.split_once('/')?;
        (h, format!("/{p}"))
    };
    let decoded = percent_decode(&path_part)?;
    if !host.is_empty() {
        return Some(PathBuf::from(format!("//{host}{decoded}")));
    }
    // Windows `file:///C:/Users/...` → `C:/Users/...`
    let normalized = strip_windows_leading_slash(&decoded);
    Some(PathBuf::from(normalized))
}

fn strip_windows_leading_slash(path: &str) -> &str {
    let bytes = path.as_bytes();
    if bytes.len() >= 3
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
    {
        &path[1..]
    } else {
        path
    }
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = hex_nibble(bytes[i + 1])?;
            let lo = hex_nibble(bytes[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Queues audio file paths to be opened and played by `PlaybackStore`.
pub fn push_paths(paths: Vec<PathBuf>) {
    let audio: Vec<PathBuf> = paths
        .into_iter()
        .filter(|path| is_supported_audio_path(path))
        .collect();
    if audio.is_empty() {
        return;
    }
    let ch = channel();
    ch.pending.store(true, Ordering::Release);
    let _ = ch.tx.unbounded_send(audio);
}

/// Routes URLs from `application.on_open_urls`: `playhead://` links go to `deep_link`, and
/// `file://` audio URLs go to `open_files`.
pub fn route_urls(urls: Vec<String>) {
    let mut deep_links = Vec::new();
    let mut files = Vec::new();
    for url in urls {
        if url.starts_with("playhead://") {
            deep_links.push(url);
        } else if let Some(path) = parse_file_url(&url) {
            if is_supported_audio_path(&path) {
                files.push(path);
            }
        }
    }
    if !deep_links.is_empty() {
        super::deep_link::push_urls(deep_links);
    }
    if !files.is_empty() {
        push_paths(files);
    }
}

/// Returns whether any audio files were already queued before the UI finished booting (so
/// `PlaybackStore` can skip restoring the previous session track on cold file launch).
pub fn has_pending() -> bool {
    channel().pending.load(Ordering::Acquire)
}

/// Claims the receiver once `PlaybackStore` is initialized.
pub fn take_receiver() -> Option<UnboundedReceiver<Vec<PathBuf>>> {
    channel().rx.lock().ok()?.take()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_file_urls_with_spaces_unicode_and_windows_drives() {
        assert_eq!(
            parse_file_url("file:///Users/edin/Music/01%20Track%20%231.flac"),
            Some(PathBuf::from("/Users/edin/Music/01 Track #1.flac"))
        );
        assert_eq!(
            parse_file_url("file://localhost/Users/edin/caf%C3%A9.mp3"),
            Some(PathBuf::from("/Users/edin/café.mp3"))
        );
        assert_eq!(
            parse_file_url("file:///C:/Users/Edin/Music/song.m4a"),
            Some(PathBuf::from("C:/Users/Edin/Music/song.m4a"))
        );
        assert_eq!(
            parse_file_url("file://nas/music/set.wav"),
            Some(PathBuf::from("//nas/music/set.wav"))
        );
        assert_eq!(parse_file_url("playhead://soundcloud/callback"), None);
    }

    #[test]
    fn filters_supported_audio_arguments_and_ignores_flags() {
        assert!(parse_audio_arg(OsStr::new("/music/track.FLAC")).is_some());
        assert!(parse_audio_arg(OsStr::new("C:\\Music\\song.opus")).is_some());
        assert!(parse_audio_arg(OsStr::new("file:///music/demo.dsf")).is_some());
        let relative = parse_audio_arg(OsStr::new("subdir/song.mp3")).unwrap();
        assert!(relative.is_absolute());
        assert!(relative.ends_with("subdir/song.mp3"));
        assert!(parse_audio_arg(OsStr::new("--updated")).is_none());
        assert!(parse_audio_arg(OsStr::new("-psn_0_12345")).is_none());
        assert!(parse_audio_arg(OsStr::new("playhead://soundcloud/callback")).is_none());
        assert!(parse_audio_arg(OsStr::new("/music/readme.txt")).is_none());
    }
}
