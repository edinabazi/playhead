//! Native self-updater sharing `electron-builder`'s `latest*.yml` / `beta*.yml` manifest format
//! on GitHub Releases (`edinabazi/playhead`).
//!
//! Handles semver comparison (including `beta.N` prereleases), streaming downloads with
//! incremental FIPS 180-4 SHA-512 verification, and per-OS atomic install + relaunch
//! (macOS `.app` bundle swap with `codesign` verification, Windows NSIS silent handoff,
//! and Linux AppImage in-place replacement).

use std::cmp::Ordering;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use base64::Engine as _;
use serde_json::Value;

use crate::error::{CoreError, Result};
use crate::http_client::{self, HttpRequest};

const REPO: &str = "edinabazi/playhead";
#[cfg(target_os = "macos")]
const BUNDLE_ID: &str = "com.playhead.app";
const API_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);

/// Parsed semantic version supporting `-alpha.N` / `-beta.N` prerelease ordering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Vec<PrePart>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrePart {
    Num(u64),
    Text(String),
}

impl Version {
    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim().trim_start_matches('v');
        let s = s.split('+').next().unwrap_or(s);
        let (core, pre_str) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        let pre = match pre_str {
            Some(p) if !p.is_empty() => p
                .split('.')
                .map(|seg| match seg.parse::<u64>() {
                    Ok(n) => PrePart::Num(n),
                    Err(_) => PrePart::Text(seg.to_ascii_lowercase()),
                })
                .collect(),
            _ => Vec::new(),
        };
        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }

    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }

    pub fn prerelease_channel(&self) -> Option<&str> {
        match self.pre.first()? {
            PrePart::Text(t) => Some(t.as_str()),
            PrePart::Num(_) => None,
        }
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                // Stable release > prerelease of same major.minor.patch.
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(other.pre.iter()) {
                        let ord = match (a, b) {
                            (PrePart::Num(x), PrePart::Num(y)) => x.cmp(y),
                            (PrePart::Text(x), PrePart::Text(y)) => x.cmp(y),
                            (PrePart::Num(_), PrePart::Text(_)) => Ordering::Less,
                            (PrePart::Text(_), PrePart::Num(_)) => Ordering::Greater,
                        };
                        if ord != Ordering::Equal {
                            return ord;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestFile {
    pub url: String,
    pub sha512: String,
    pub size: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateManifest {
    pub version: String,
    pub files: Vec<ManifestFile>,
    pub path: Option<String>,
    pub sha512: Option<String>,
}

/// Information about an available update ready to download or open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub tag: String,
    pub release_url: String,
    pub release_notes: Option<String>,
    pub asset_name: String,
    pub asset_url: String,
    pub sha512: String,
    pub size: Option<u64>,
    pub is_prerelease: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateCheck {
    UpToDate,
    Available(UpdateInfo),
}

/// Parses `electron-builder`'s flat `latest*.yml` / `beta*.yml` format.
pub fn parse_manifest(yaml: &str) -> Result<UpdateManifest> {
    let mut version = String::new();
    let mut path = None;
    let mut sha512 = None;
    let mut files: Vec<ManifestFile> = Vec::new();
    let mut current: Option<(String, String, Option<u64>)> = None;
    let mut in_files = false;

    let unquote = |raw: &str| -> String {
        let s = raw.trim();
        if (s.starts_with('\'') && s.ends_with('\'')) || (s.starts_with('"') && s.ends_with('"')) {
            s[1..s.len().saturating_sub(1)].to_string()
        } else {
            s.to_string()
        }
    };

    let flush = |cur: &mut Option<(String, String, Option<u64>)>, out: &mut Vec<ManifestFile>| {
        if let Some((u, h, sz)) = cur.take() {
            if !u.is_empty() && !h.is_empty() {
                out.push(ManifestFile {
                    url: u,
                    sha512: h,
                    size: sz,
                });
            }
        }
    };

    for line in yaml.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            flush(&mut current, &mut files);
            in_files = false;
            if let Some((key, val)) = trimmed.split_once(':') {
                match key.trim() {
                    "version" => version = unquote(val),
                    "path" => path = Some(unquote(val)),
                    "sha512" => sha512 = Some(unquote(val)),
                    "files" => in_files = true,
                    _ => {}
                }
            }
            continue;
        }
        if !in_files {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('-') {
            flush(&mut current, &mut files);
            let mut entry = (String::new(), String::new(), None);
            if let Some((key, val)) = rest.trim().split_once(':') {
                apply_file_field(&mut entry, key.trim(), &unquote(val));
            }
            current = Some(entry);
        } else if let Some(entry) = current.as_mut() {
            if let Some((key, val)) = trimmed.split_once(':') {
                apply_file_field(entry, key.trim(), &unquote(val));
            }
        }
    }
    flush(&mut current, &mut files);

    if version.is_empty() {
        return Err(CoreError::Other("Update manifest is missing version.".into()));
    }
    if files.is_empty() {
        if let (Some(p), Some(h)) = (path.clone(), sha512.clone()) {
            files.push(ManifestFile {
                url: p,
                sha512: h,
                size: None,
            });
        }
    }
    Ok(UpdateManifest {
        version,
        files,
        path,
        sha512,
    })
}

fn apply_file_field(entry: &mut (String, String, Option<u64>), key: &str, val: &str) {
    match key {
        "url" => entry.0 = val.to_string(),
        "sha512" => entry.1 = val.to_string(),
        "size" => entry.2 = val.parse().ok(),
        _ => {}
    }
}

/// Picks the downloadable update asset for `(os, arch)` from a manifest.
pub fn select_manifest_file<'a>(
    manifest: &'a UpdateManifest,
    os: &str,
    arch: &str,
) -> Option<&'a ManifestFile> {
    match os {
        "macos" => {
            let is_arm64 = arch == "aarch64" || arch == "arm64";
            let zips: Vec<&ManifestFile> = manifest
                .files
                .iter()
                .filter(|f| f.url.ends_with(".zip"))
                .collect();
            let matching = zips
                .iter()
                .copied()
                .find(|f| f.url.contains("arm64") == is_arm64);
            matching.or_else(|| zips.first().copied())
        }
        "windows" => manifest
            .files
            .iter()
            .find(|f| f.url.ends_with(".exe")),
        // Every Linux release has an x86_64 AppImage, and from 1.0.0-beta.1 an aarch64 one too.
        // An AppImage for the other architecture would not start, so there is no fallback: a
        // release without one for this machine is not offered.
        "linux" => {
            let is_arm64 = arch == "aarch64" || arch == "arm64";
            manifest
                .files
                .iter()
                .filter(|f| f.url.ends_with(".AppImage"))
                .find(|f| f.url.contains("aarch64") == is_arm64)
        }
        _ => manifest.files.first(),
    }
}

fn manifest_filenames(os: &str, prerelease_channel: Option<&str>) -> Vec<String> {
    let suffix = match os {
        "macos" => "-mac.yml",
        "linux" => "-linux.yml",
        _ => ".yml",
    };
    let mut names = Vec::new();
    if let Some(ch) = prerelease_channel {
        names.push(format!("{ch}{suffix}"));
    }
    names.push(format!("latest{suffix}"));
    names
}

/// Whether this running installation can self-install updates in place.
pub fn can_self_install() -> bool {
    #[cfg(target_os = "macos")]
    {
        current_mac_app_bundle().is_some()
    }
    #[cfg(target_os = "windows")]
    {
        true
    }
    #[cfg(target_os = "linux")]
    {
        std::env::var_os("APPIMAGE")
            .map(PathBuf::from)
            .is_some_and(|p| p.is_absolute() && p.is_file())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        false
    }
}

#[cfg(target_os = "macos")]
pub fn current_mac_app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // `.../Playhead.app/Contents/MacOS/Playhead` -> `.../Playhead.app`
    let macos_dir = exe.parent()?;
    if macos_dir.file_name().and_then(|s| s.to_str()) != Some("MacOS") {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name().and_then(|s| s.to_str()) != Some("Contents") {
        return None;
    }
    let app_bundle = contents_dir.parent()?;
    if app_bundle.extension().and_then(|s| s.to_str()) != Some("app") {
        return None;
    }
    Some(app_bundle.to_path_buf())
}

/// Checks GitHub Releases for a newer version of Playhead.
///
/// When `include_beta` is true (or `current_version` is itself a beta prerelease), checks both
/// stable and `beta` prereleases (skipping drafts and `alpha` builds).
pub fn check_for_update(current_version: &str, include_beta: bool) -> Result<UpdateCheck> {
    let current = Version::parse(current_version)
        .ok_or_else(|| CoreError::Other(format!("Invalid current version: {current_version}")))?;
    let allow_beta = include_beta || current.prerelease_channel() == Some("beta");
    let ua = format!("Playhead/{current_version}");

    let candidate = if allow_beta {
        fetch_best_release(&ua, true)?
    } else {
        fetch_latest_stable_release(&ua)?
    };
    let Some(rel) = candidate else {
        return Ok(UpdateCheck::UpToDate);
    };
    if rel.version <= current {
        return Ok(UpdateCheck::UpToDate);
    }

    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let channel = rel.is_prerelease.then(|| rel.version.prerelease_channel()).flatten();
    let manifest_names = manifest_filenames(os, channel);
    let mut manifest_opt = None;
    for name in &manifest_names {
        let url = format!(
            "https://github.com/{REPO}/releases/download/{}/{name}",
            rel.tag
        );
        let req = HttpRequest::get(&url)
            .header("User-Agent", &ua)
            .timeout(API_TIMEOUT);
        if let Ok(resp) = http_client::send(&req) {
            if (200..300).contains(&resp.status) {
                if let Ok(parsed) = parse_manifest(&resp.text()) {
                    manifest_opt = Some(parsed);
                    break;
                }
            }
        }
    }
    let manifest = manifest_opt.ok_or_else(|| {
        CoreError::Other(format!(
            "Release {} is missing its update manifest for {os}.",
            rel.tag
        ))
    })?;
    let file = select_manifest_file(&manifest, os, arch).ok_or_else(|| {
        CoreError::Other(format!(
            "Release {} has no installable asset for {os}/{arch}.",
            rel.tag
        ))
    })?;
    let asset_url = if file.url.starts_with("http://") || file.url.starts_with("https://") {
        file.url.clone()
    } else {
        format!(
            "https://github.com/{REPO}/releases/download/{}/{}",
            rel.tag, file.url
        )
    };
    Ok(UpdateCheck::Available(UpdateInfo {
        version: manifest.version.clone(),
        tag: rel.tag,
        release_url: rel.html_url,
        release_notes: rel.body,
        asset_name: file.url.clone(),
        asset_url,
        sha512: file.sha512.clone(),
        size: file.size,
        is_prerelease: rel.is_prerelease,
    }))
}

struct GitHubRelease {
    tag: String,
    version: Version,
    html_url: String,
    body: Option<String>,
    is_prerelease: bool,
}

fn fetch_latest_stable_release(ua: &str) -> Result<Option<GitHubRelease>> {
    let req = HttpRequest::get(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", ua)
        .timeout(API_TIMEOUT);
    let resp = http_client::send(&req)?;
    if resp.status == 404 {
        return Ok(None);
    }
    if !(200..300).contains(&resp.status) {
        return Err(CoreError::Other(format!(
            "GitHub returned HTTP {}",
            resp.status
        )));
    }
    let val: Value = serde_json::from_slice(&resp.body)
        .map_err(|e| CoreError::Other(format!("Invalid GitHub release JSON: {e}")))?;
    Ok(parse_github_release(&val))
}

fn fetch_best_release(ua: &str, allow_beta: bool) -> Result<Option<GitHubRelease>> {
    let req = HttpRequest::get(format!(
        "https://api.github.com/repos/{REPO}/releases?per_page=15"
    ))
    .header("Accept", "application/vnd.github+json")
    .header("User-Agent", ua)
    .timeout(API_TIMEOUT);
    let resp = http_client::send(&req)?;
    if resp.status == 404 {
        return Ok(None);
    }
    if !(200..300).contains(&resp.status) {
        return Err(CoreError::Other(format!(
            "GitHub returned HTTP {}",
            resp.status
        )));
    }
    let list: Vec<Value> = serde_json::from_slice(&resp.body)
        .map_err(|e| CoreError::Other(format!("Invalid GitHub releases JSON: {e}")))?;
    let mut best: Option<GitHubRelease> = None;
    for entry in &list {
        if entry.get("draft").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let Some(rel) = parse_github_release(entry) else {
            continue;
        };
        if rel.is_prerelease && (!allow_beta || rel.version.prerelease_channel() != Some("beta")) {
            continue;
        }
        if best.as_ref().is_none_or(|b| rel.version > b.version) {
            best = Some(rel);
        }
    }
    Ok(best)
}

fn parse_github_release(val: &Value) -> Option<GitHubRelease> {
    let tag = val.get("tag_name")?.as_str()?.trim().to_string();
    let version = Version::parse(&tag)?;
    let html_url = val
        .get("html_url")
        .and_then(Value::as_str)
        .unwrap_or("https://github.com/edinabazi/playhead/releases")
        .to_string();
    let body = val
        .get("body")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let is_prerelease = val
        .get("prerelease")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || version.is_prerelease();
    Some(GitHubRelease {
        tag,
        version,
        html_url,
        body,
        is_prerelease,
    })
}

/// Streams `info.asset_url` to `dest_dir`, verifies its base64 SHA-512 hash, and returns the file path.
pub fn download_update(
    info: &UpdateInfo,
    dest_dir: &Path,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<PathBuf> {
    fs::create_dir_all(dest_dir)?;
    let safe_name = Path::new(&info.asset_name)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CoreError::Other("Invalid update asset filename.".into()))?;
    let final_path = dest_dir.join(safe_name);
    let part_path = dest_dir.join(format!("{safe_name}.part"));

    // Reuse an already-downloaded verified file if it matches the expected SHA-512.
    if final_path.is_file() {
        if let Ok(existing_hash) = sha512_file_base64(&final_path) {
            if existing_hash == info.sha512 {
                let len = fs::metadata(&final_path).ok().map(|m| m.len());
                on_progress(len.unwrap_or(0), len);
                return Ok(final_path);
            }
        }
        let _ = fs::remove_file(&final_path);
    }

    let req = HttpRequest::get(&info.asset_url)
        .header("User-Agent", "Playhead-Updater/1.0")
        .timeout(DOWNLOAD_TIMEOUT);
    let mut resp = http_client::send_stream(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(CoreError::Other(format!(
            "Update download failed with HTTP {}",
            resp.status
        )));
    }
    let total = resp
        .header("content-length")
        .and_then(|v| v.parse::<u64>().ok())
        .or(info.size);

    let mut file = File::create(&part_path)?;
    let mut hasher = Sha512::new();
    let mut buf = [0u8; 64 * 1024];
    let mut downloaded = 0u64;
    let write_res: Result<()> = (|| {
        loop {
            let n = resp.reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
            downloaded += n as u64;
            on_progress(downloaded, total);
        }
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if let Err(err) = write_res {
        let _ = fs::remove_file(&part_path);
        return Err(err);
    }

    let digest = hasher.finalize();
    let actual_b64 = base64::engine::general_purpose::STANDARD.encode(digest);
    if actual_b64 != info.sha512 {
        let _ = fs::remove_file(&part_path);
        return Err(CoreError::Other(
            "Downloaded update failed SHA-512 verification.".into(),
        ));
    }
    fs::rename(&part_path, &final_path)?;
    Ok(final_path)
}

fn sha512_file_base64(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha512::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(base64::engine::general_purpose::STANDARD.encode(hasher.finalize()))
}

/// Applies a verified downloaded update and spawns the relaunch handoff. The caller should quit
/// the app immediately when this returns `Ok(())`.
pub fn install_and_relaunch(downloaded: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        install_macos(downloaded)
    }
    #[cfg(target_os = "windows")]
    {
        install_windows(downloaded)
    }
    #[cfg(target_os = "linux")]
    {
        install_linux_appimage(downloaded)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = downloaded;
        Err(CoreError::Unsupported(
            "Automatic update installation is not supported on this platform.".into(),
        ))
    }
}

#[cfg(target_os = "macos")]
fn install_macos(zip_path: &Path) -> Result<()> {
    let target_app = current_mac_app_bundle().ok_or_else(|| {
        CoreError::Other("Updates can only self-install from a packaged Playhead.app.".into())
    })?;
    let staging = zip_path
        .parent()
        .unwrap_or_else(|| Path::new("/tmp"))
        .join(format!("staging-{}", std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging)?;

    let ditto = Command::new("/usr/bin/ditto")
        .arg("-x")
        .arg("-k")
        .arg(zip_path)
        .arg(&staging)
        .status()?;
    if !ditto.success() {
        let _ = fs::remove_dir_all(&staging);
        return Err(CoreError::Other("Could not extract the macOS update zip.".into()));
    }

    let staged_app = find_app_bundle(&staging).ok_or_else(|| {
        let _ = fs::remove_dir_all(&staging);
        CoreError::Other("Update zip did not contain a .app bundle.".into())
    })?;

    // Verify bundle identifier and code signature before touching the installed bundle.
    let plist_path = staged_app.join("Contents").join("Info.plist");
    let plist_text = fs::read_to_string(&plist_path).unwrap_or_default();
    if !plist_text.contains(BUNDLE_ID) {
        let _ = fs::remove_dir_all(&staging);
        return Err(CoreError::Other(
            "Update bundle identifier does not match com.playhead.app.".into(),
        ));
    }
    let verify = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&staged_app)
        .status()?;
    if !verify.success() {
        let _ = fs::remove_dir_all(&staging);
        return Err(CoreError::Other(
            "Update code signature verification failed.".into(),
        ));
    }

    let pid = std::process::id();
    let script = r#"
pid="$1"
src="$2"
dst="$3"
staging="$4"
backup="${dst}.old"
i=0
while kill -0 "$pid" 2>/dev/null && [ "$i" -lt 150 ]; do
  sleep 0.2
  i=$((i + 1))
done
rm -rf "$backup"
if mv "$dst" "$backup"; then
  if mv "$src" "$dst"; then
    rm -rf "$backup"
  else
    mv "$backup" "$dst"
    rm -rf "$staging"
    exit 1
  fi
else
  rm -rf "$staging"
  exit 1
fi
rm -rf "$staging"
open -n "$dst"
"#;
    Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .arg("playhead-updater")
        .arg(pid.to_string())
        .arg(&staged_app)
        .arg(&target_app)
        .arg(&staging)
        .spawn()?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn find_app_bundle(dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && path.extension().and_then(|e| e.to_str()) == Some("app") {
            return Some(path);
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn install_windows(installer_exe: &Path) -> Result<()> {
    Command::new(installer_exe)
        .args(["/S", "--updated", "--force-run"])
        .spawn()?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn install_linux_appimage(new_appimage: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let target = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| {
            CoreError::Other("Automatic updates on Linux require running from the AppImage.".into())
        })?;
    let parent = target
        .parent()
        .ok_or_else(|| CoreError::Other("Invalid APPIMAGE path.".into()))?;
    let tmp = parent.join(format!(".playhead-update-{}.AppImage", std::process::id()));
    fs::copy(new_appimage, &tmp)?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))?;
    fs::rename(&tmp, &target)?;
    // The new copy starts only once this process has exited. Started right away, it would find
    // this one still holding the single-instance lock, hand its launch over to it and exit, and
    // this one would then quit too, leaving nothing running. Waiting also keeps two processes
    // from sharing the library while this one writes its last changes.
    let script = r#"
pid="$1"
target="$2"
i=0
while kill -0 "$pid" 2>/dev/null && [ "$i" -lt 150 ]; do
  sleep 0.2
  i=$((i + 1))
done
APPIMAGE_SILENT_INSTALL=true exec "$target"
"#;
    Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .arg("playhead-updater")
        .arg(std::process::id().to_string())
        .arg(&target)
        .spawn()?;
    Ok(())
}

/// Pure-Rust FIPS 180-4 SHA-512 implementation (zero extra dependencies).
pub struct Sha512 {
    state: [u64; 8],
    buf: [u8; 128],
    buf_len: usize,
    total_len: u128,
}

impl Sha512 {
    pub fn new() -> Self {
        Self {
            state: [
                0x6a09e667f3bcc908,
                0xbb67ae8584caa73b,
                0x3c6ef372fe94f82b,
                0xa54ff53a5f1d36f1,
                0x510e527fade682d1,
                0x9b05688c2b3e6c1f,
                0x1f83d9abfb41bd6b,
                0x5be0cd19137e2179,
            ],
            buf: [0u8; 128],
            buf_len: 0,
            total_len: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_len += data.len() as u128;
        if self.buf_len > 0 {
            let need = 128 - self.buf_len;
            let take = need.min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 128 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 128 {
            let mut block = [0u8; 128];
            block.copy_from_slice(&data[..128]);
            self.compress(&block);
            data = &data[128..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    pub fn finalize(mut self) -> [u8; 64] {
        let bit_len = self.total_len * 8;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 112 {
            self.buf[self.buf_len..].fill(0);
            let block = self.buf;
            self.compress(&block);
            self.buf.fill(0);
        } else {
            self.buf[self.buf_len..112].fill(0);
        }
        self.buf[112..128].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        self.compress(&block);
        let mut out = [0u8; 64];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 8..(i + 1) * 8].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; 128]) {
        const K: [u64; 80] = [
            0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc,
            0x3956c25bf348b538, 0x59f111f1b605d019, 0x923f82a4af194f9b, 0xab1c5ed5da6d8118,
            0xd807aa98a3030242, 0x12835b0145706fbe, 0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2,
            0x72be5d74f27b896f, 0x80deb1fe3b1696b1, 0x9bdc06a725c71235, 0xc19bf174cf692694,
            0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65,
            0x2de92c6f592b0275, 0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5,
            0x983e5152ee66dfab, 0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4,
            0xc6e00bf33da88fc2, 0xd5a79147930aa725, 0x06ca6351e003826f, 0x142929670a0e6e70,
            0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed, 0x53380d139d95b3df,
            0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b,
            0xa2bfe8a14cf10364, 0xa81a664bbc423001, 0xc24b8b70d0f89791, 0xc76c51a30654be30,
            0xd192e819d6ef5218, 0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8,
            0x19a4c116b8d2d0c8, 0x1e376c085141ab53, 0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8,
            0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373, 0x682e6ff3d6b2b8a3,
            0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec,
            0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915, 0xc67178f2e372532b,
            0xca273eceea26619c, 0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178,
            0x06f067aa72176fba, 0x0a637dc5a2c898a6, 0x113f9804bef90dae, 0x1b710b35131c471b,
            0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc, 0x431d67c49c100d4c,
            0x4cc5d4becb3e42b6, 0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817,
        ];
        let mut w = [0u64; 80];
        for i in 0..16 {
            w[i] = u64::from_be_bytes([
                block[i * 8],
                block[i * 8 + 1],
                block[i * 8 + 2],
                block[i * 8 + 3],
                block[i * 8 + 4],
                block[i * 8 + 5],
                block[i * 8 + 6],
                block[i * 8 + 7],
            ]);
        }
        for i in 16..80 {
            let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
            let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..80 {
            let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

impl Default for Sha512 {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_ordering_matches_prereleases() {
        let v = |s| Version::parse(s).unwrap();
        assert!(v("0.4.1") < v("1.0.0-alpha.0"));
        assert!(v("1.0.0-alpha.0") < v("1.0.0-beta.1"));
        assert!(v("1.0.0-beta.1") < v("1.0.0-beta.2"));
        assert!(v("1.0.0-beta.2") < v("1.0.0-beta.10"));
        assert!(v("1.0.0-beta.10") < v("1.0.0"));
        assert!(v("v1.0.0") < v("1.0.1"));
        assert_eq!(v("v1.0.0-beta.1").prerelease_channel(), Some("beta"));
    }

    #[test]
    fn parses_electron_builder_manifest_and_selects_arch() {
        let yaml = r#"
version: 1.0.0-beta.1
files:
  - url: Playhead-mac-arm64.zip
    sha512: armHash==
    size: 12345
  - url: Playhead-mac-x64.zip
    sha512: x64Hash==
    size: 23456
  - url: Playhead-mac-arm64.dmg
    sha512: dmgHash==
    size: 34567
path: Playhead-mac-arm64.zip
sha512: armHash==
releaseDate: '2026-12-06T12:00:00.000Z'
"#;
        let m = parse_manifest(yaml).unwrap();
        assert_eq!(m.version, "1.0.0-beta.1");
        assert_eq!(m.files.len(), 3);
        assert_eq!(
            select_manifest_file(&m, "macos", "aarch64").unwrap().url,
            "Playhead-mac-arm64.zip"
        );
        assert_eq!(
            select_manifest_file(&m, "macos", "x86_64").unwrap().url,
            "Playhead-mac-x64.zip"
        );
    }

    #[test]
    fn linux_selects_the_appimage_for_its_arch() {
        let yaml = r#"
version: 1.0.0-beta.1
files:
  - url: Playhead-linux-x86_64.AppImage
    sha512: x64Hash==
    size: 1
  - url: Playhead-linux-amd64.deb
    sha512: debHash==
    size: 2
  - url: Playhead-linux-aarch64.AppImage
    sha512: armHash==
    size: 3
  - url: Playhead-linux-arm64.deb
    sha512: armDebHash==
    size: 4
path: Playhead-linux-x86_64.AppImage
sha512: x64Hash==
releaseDate: '2026-12-06T12:00:00.000Z'
"#;
        let m = parse_manifest(yaml).unwrap();
        assert_eq!(
            select_manifest_file(&m, "linux", "x86_64").unwrap().url,
            "Playhead-linux-x86_64.AppImage"
        );
        assert_eq!(
            select_manifest_file(&m, "linux", "aarch64").unwrap().url,
            "Playhead-linux-aarch64.AppImage"
        );

        let x64_only = r#"
version: 1.0.0-beta.0
files:
  - url: Playhead-linux-x86_64.AppImage
    sha512: x64Hash==
    size: 1
path: Playhead-linux-x86_64.AppImage
sha512: x64Hash==
"#;
        let m = parse_manifest(x64_only).unwrap();
        assert!(select_manifest_file(&m, "linux", "aarch64").is_none());
    }

    #[test]
    fn sha512_matches_nist_abc_vector() {
        let mut h = Sha512::new();
        h.update(b"abc");
        let digest = h.finalize();
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
        );
    }
}
