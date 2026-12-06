//! Shared client for Playhead's Cloudflare Worker integrations broker
//! (`docs/integrations-broker.md`), plus atomic 0600 file writes for integration sessions.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::error::{CoreError, Result};
use crate::http_client::{self, HttpRequest};

/// Default hosted broker that holds Playhead's Last.fm and SoundCloud API secrets.
pub const DEFAULT_BROKER_URL: &str = "https://playhead-integrations-broker.edin-cee.workers.dev";
/// Environment override for pointing at a self-hosted or dev broker instance.
pub const BROKER_URL_ENV: &str = "PLAYHEAD_INTEGRATIONS_BROKER_URL";

const BROKER_TIMEOUT: Duration = Duration::from_secs(15);

/// Resolves the integrations broker base URL (trimmed of trailing slashes).
pub fn broker_base_url() -> String {
    std::env::var(BROKER_URL_ENV)
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            option_env!("PLAYHEAD_INTEGRATIONS_BROKER_URL")
                .map(|s| s.trim().trim_end_matches('/').to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| DEFAULT_BROKER_URL.to_string())
}

/// Posts a JSON payload to the integrations broker and parses the JSON response.
pub fn post_json<Req: Serialize, Resp: DeserializeOwned>(path: &str, payload: &Req) -> Result<Resp> {
    let url = format!("{}{path}", broker_base_url());
    let body = serde_json::to_vec(payload)
        .map_err(|error| CoreError::Other(format!("Failed to serialize broker request: {error}")))?;
    let request = HttpRequest::post(url, body)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .timeout(BROKER_TIMEOUT);
    let response = http_client::send(&request)?;
    let text = response.text();
    let parsed: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    if !(200..300).contains(&response.status) {
        let message = parsed
            .get("error")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("Integrations broker returned HTTP {}", response.status));
        return Err(CoreError::Other(message));
    }
    serde_json::from_value(parsed).map_err(|error| {
        CoreError::Other(format!(
            "Integrations broker returned unexpected JSON for {path}: {error}"
        ))
    })
}

static SECRET_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Atomically writes a JSON file with restrictive `0600` permissions on Unix.
pub fn write_secret_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|error| CoreError::Other(format!("Failed to serialize JSON: {error}")))?;
    bytes.push(b'\n');

    let temp = path.with_file_name(format!(
        ".playhead-secret-{}-{}.tmp",
        std::process::id(),
        SECRET_TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let write_result = (|| -> std::io::Result<()> {
        let mut file = create_restricted_file(&temp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    write_result?;
    Ok(())
}

#[cfg(unix)]
fn create_restricted_file(path: &Path) -> std::io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
}

#[cfg(not(unix))]
fn create_restricted_file(path: &Path) -> std::io::Result<fs::File> {
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
}
