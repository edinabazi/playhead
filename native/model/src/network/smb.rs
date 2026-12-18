//! Resolves `smb://[user@]host/share/path` URLs onto OS-mounted paths or UNC paths so Playhead
//! can scan and play SMB shares cleanly across macOS, Windows, and Linux.

#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;

use url::Url;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmbTarget {
    pub host: String,
    pub share: String,
    /// Relative path inside the share, using `/` separators (may be empty for the share root).
    pub subpath: String,
    pub username: Option<String>,
}

/// Parses an `smb://` URL into host, share, and relative subpath.
pub fn parse_smb_url(raw: &str) -> Option<SmbTarget> {
    let url = Url::parse(raw.trim()).ok()?;
    if !url.scheme().eq_ignore_ascii_case("smb") {
        return None;
    }
    let host = url.host_str()?.to_string();
    let mut segments = url.path_segments()?.filter(|s| !s.is_empty());
    let share = percent_decode(segments.next()?);
    let subpath = segments.map(percent_decode).collect::<Vec<_>>().join("/");
    let username = (!url.username().is_empty()).then(|| percent_decode(url.username()));
    Some(SmbTarget {
        host,
        share,
        subpath,
        username,
    })
}

/// Returns true if `path` starts with `smb://` (case-insensitive).
pub fn is_smb_url(path: &str) -> bool {
    let trimmed = path.trim_start();
    trimmed.len() >= 6 && trimmed[..6].eq_ignore_ascii_case("smb://")
}

/// Maps an `smb://` URL to a local filesystem path if the share is already mounted (macOS
/// `/Volumes/<share>`, Linux GVFS/mnt) or directly as a UNC path on Windows (`\\host\share\...`).
pub fn resolve_mounted_path(raw: &str) -> Option<PathBuf> {
    let target = parse_smb_url(raw)?;
    resolve_target(&target)
}

#[cfg(target_os = "windows")]
fn resolve_target(target: &SmbTarget) -> Option<PathBuf> {
    let mut unc = format!("\\\\{}\\{}", target.host, target.share);
    if !target.subpath.is_empty() {
        unc.push('\\');
        unc.push_str(&target.subpath.replace('/', "\\"));
    }
    Some(PathBuf::from(unc))
}

#[cfg(target_os = "macos")]
fn resolve_target(target: &SmbTarget) -> Option<PathBuf> {
    let volume = PathBuf::from("/Volumes").join(&target.share);
    if volume.exists() {
        return Some(join_subpath(&volume, &target.subpath));
    }
    None
}

#[cfg(all(unix, not(target_os = "macos")))]
fn resolve_target(target: &SmbTarget) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(xdg) = std::env::var("XDG_RUNTIME_DIR") {
        candidates.push(PathBuf::from(xdg).join(format!(
            "gvfs/smb-share:server={},share={}",
            target.host, target.share
        )));
    }
    candidates.push(PathBuf::from("/mnt").join(&target.share));
    candidates.push(PathBuf::from("/media").join(&target.share));
    for base in candidates {
        if base.exists() {
            return Some(join_subpath(&base, &target.subpath));
        }
    }
    None
}

#[cfg(unix)]
fn join_subpath(base: &Path, subpath: &str) -> PathBuf {
    if subpath.is_empty() {
        base.to_path_buf()
    } else {
        base.join(subpath)
    }
}

/// Formats a Windows UNC path for an `SmbTarget` (platform-independent helper for display/tests).
pub fn unc_path(target: &SmbTarget) -> String {
    let mut unc = format!("\\\\{}\\{}", target.host, target.share);
    if !target.subpath.is_empty() {
        unc.push('\\');
        unc.push_str(&target.subpath.replace('/', "\\"));
    }
    unc
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(val) = u8::from_str_radix(
                std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or_default(),
                16,
            ) {
                out.push(val);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_smb_urls_with_encoded_spaces() {
        let target =
            parse_smb_url("smb://alice@nas.local/Music%20Library/Techno/Track%2001.flac").unwrap();
        assert_eq!(target.host, "nas.local");
        assert_eq!(target.share, "Music Library");
        assert_eq!(target.subpath, "Techno/Track 01.flac");
        assert_eq!(target.username.as_deref(), Some("alice"));
        assert_eq!(
            unc_path(&target),
            r"\\nas.local\Music Library\Techno\Track 01.flac"
        );
    }

    #[test]
    fn detects_smb_scheme_case_insensitively() {
        assert!(is_smb_url("SMB://server/share"));
        assert!(is_smb_url("smb://192.168.1.5/music"));
        assert!(!is_smb_url("https://example.com/song.mp3"));
    }
}
