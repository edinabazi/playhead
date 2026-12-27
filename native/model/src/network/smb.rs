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
    const PREFIX: &str = "smb://";
    path.trim_start()
        .get(..PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(PREFIX))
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
        assert!(is_smb_url("  SmB://server/Музыка"));
        assert!(!is_smb_url("https://example.com/song.mp3"));
    }

    #[test]
    fn rejects_local_paths_even_when_the_prefix_splits_a_utf8_character() {
        assert!(!is_smb_url(r"D:\Музыка\track.flac"));
        assert!(!is_smb_url(r"C:\Music\track.flac"));
        assert!(!is_smb_url("/tmp/音楽/曲.flac"));
        assert!(!is_smb_url("  /tmp/🎧/track.flac"));
        assert!(!is_smb_url(""));
    }

    #[test]
    fn handles_unicode_on_either_side_of_the_scheme_boundary() {
        for folder in ["Музыка", "音楽", "🎧", "e\u{301}"] {
            for padding in 0..=6 {
                let local = format!(r"D:\{}{folder}\песня.flac", "a".repeat(padding));
                assert!(!is_smb_url(&local));
            }
            assert!(!is_smb_url(&format!(r"\\nas\{folder}\песня.flac")));
            let url = format!("smb://nas/{folder}/песня.flac");
            assert!(is_smb_url(&url));
            let target = parse_smb_url(&url).unwrap();
            assert_eq!(unc_path(&target), format!(r"\\nas\{folder}\песня.flac"));
        }
    }
}
