//! Anonymous PostHog telemetry matching Electron's `src/main/telemetry.ts`.
//!
//! Uses `telemetry.json` in the user data folder (`anonymousId`, `installedTracked`) so users
//! upgrading from 0.4 keep their anonymous distinct ID and do not re-fire `app_installed`.
//! `POSTHOG_PROJECT_API_KEY` and `POSTHOG_HOST` are baked in at compile time during CI builds,
//! with optional runtime environment overrides for local testing.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::http_client::{self, HttpRequest};

const DEFAULT_POSTHOG_HOST: &str = "https://eu.i.posthog.com";
const TELEMETRY_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryState {
    pub anonymous_id: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub installed_tracked: bool,
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Serialize)]
struct TelemetryPayload<'a> {
    api_key: &'a str,
    event: &'a str,
    distinct_id: &'a str,
    timestamp: String,
    properties: Map<String, Value>,
}

/// Resolves the PostHog project API key (runtime env overrides compile-time baked key).
pub fn posthog_api_key() -> Option<String> {
    if let Ok(value) = std::env::var("POSTHOG_PROJECT_API_KEY") {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    option_env!("POSTHOG_PROJECT_API_KEY")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Resolves the PostHog host URL (runtime env overrides compile-time baked host).
pub fn posthog_host() -> String {
    if let Ok(value) = std::env::var("POSTHOG_HOST") {
        let trimmed = value.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    option_env!("POSTHOG_HOST")
        .map(|s| s.trim().trim_end_matches('/'))
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_POSTHOG_HOST)
        .to_string()
}

/// Matches Electron's `process.platform` values so PostHog charts stay continuous across 0.4 → 1.0.
pub fn platform_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "windows") {
        "win32"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        std::env::consts::OS
    }
}

/// Validates event names against Electron's `/^[a-z][a-z0-9_]{1,63}$/`.
pub fn is_valid_event_name(event: &str) -> bool {
    let bytes = event.as_bytes();
    if bytes.len() < 2 || bytes.len() > 64 {
        return false;
    }
    if !bytes[0].is_ascii_lowercase() {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
}

/// Keeps only string, number, and boolean properties, clamping keys to 64 chars and strings to 120.
pub fn sanitize_properties(properties: &BTreeMap<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (key, value) in properties {
        let clean_val = match value {
            Value::String(s) => Value::String(s.chars().take(120).collect()),
            Value::Number(_) | Value::Bool(_) => value.clone(),
            _ => continue,
        };
        let clean_key: String = key.chars().take(64).collect();
        out.insert(clean_key, clean_val);
    }
    out
}

pub fn read_state(path: &Path) -> TelemetryState {
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(parsed) = serde_json::from_str::<TelemetryState>(&raw) {
            if !parsed.anonymous_id.trim().is_empty() {
                return parsed;
            }
        }
    }
    TelemetryState {
        anonymous_id: generate_uuid_v4(),
        installed_tracked: false,
    }
}

pub fn write_state(path: &Path, state: &TelemetryState) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut json) = serde_json::to_string_pretty(state) {
        json.push('\n');
        let _ = fs::write(path, json);
    }
}

/// Sends a single anonymous event to PostHog. Never fails loudly or blocks app behaviour.
pub fn track_event(
    state_path: &Path,
    event: &str,
    app_version: &str,
    properties: &BTreeMap<String, Value>,
) -> bool {
    if !is_valid_event_name(event) {
        return false;
    }
    let Some(api_key) = posthog_api_key() else {
        return false;
    };
    let state = read_state(state_path);
    send_with_state(&api_key, &posthog_host(), &state, event, app_version, properties)
}

/// Tracks `app_installed` (once per install, persisted in `telemetry.json`) and `app_opened`.
pub fn track_app_launch(
    state_path: &Path,
    app_version: &str,
    launch_properties: &BTreeMap<String, Value>,
) {
    let Some(api_key) = posthog_api_key() else {
        return;
    };
    let host = posthog_host();
    let mut state = read_state(state_path);
    if !state.installed_tracked {
        let mut props = BTreeMap::new();
        props.insert("first_version".to_string(), Value::String(app_version.to_string()));
        if send_with_state(&api_key, &host, &state, "app_installed", app_version, &props) {
            state.installed_tracked = true;
            write_state(state_path, &state);
        }
    }
    let _ = send_with_state(
        &api_key,
        &host,
        &state,
        "app_opened",
        app_version,
        launch_properties,
    );
}

fn send_with_state(
    api_key: &str,
    host: &str,
    state: &TelemetryState,
    event: &str,
    app_version: &str,
    properties: &BTreeMap<String, Value>,
) -> bool {
    let mut props = sanitize_properties(properties);
    props.insert("app_version".to_string(), Value::String(app_version.to_string()));
    props.insert("platform".to_string(), Value::String(platform_name().to_string()));

    let payload = TelemetryPayload {
        api_key,
        event,
        distinct_id: &state.anonymous_id,
        timestamp: iso8601_utc_now(),
        properties: props,
    };
    let Ok(body) = serde_json::to_vec(&payload) else {
        return false;
    };
    let url = format!("{}/capture/", host.trim_end_matches('/'));
    let request = HttpRequest::post(url, body)
        .header("Content-Type", "application/json")
        .timeout(TELEMETRY_TIMEOUT);
    match http_client::send(&request) {
        Ok(resp) => (200..300).contains(&resp.status),
        Err(_) => false,
    }
}

/// Formats current UTC time as `YYYY-MM-DDTHH:MM:SS.mmmZ` without pulling in chrono.
fn iso8601_utc_now() -> String {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let total_secs = dur.as_secs();
    let millis = dur.subsec_millis();
    let days = (total_secs / 86_400) as i64;
    let rem = total_secs % 86_400;
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;
    // Howard Hinnant's civil-from-days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}.{millis:03}Z")
}

fn generate_uuid_v4() -> String {
    let mut b = [0u8; 16];
    fill_random(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13],
        b[14], b[15]
    )
}

#[cfg(unix)]
fn fill_random(buf: &mut [u8]) {
    use std::io::Read;
    if let Ok(mut f) = fs::File::open("/dev/urandom") {
        if f.read_exact(buf).is_ok() {
            return;
        }
    }
    fill_random_fallback(buf);
}

#[cfg(not(unix))]
fn fill_random(buf: &mut [u8]) {
    fill_random_fallback(buf);
}

fn fill_random_fallback(buf: &mut [u8]) {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut offset = 0;
    while offset < buf.len() {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(nanos);
        h.write_u32(std::process::id());
        h.write_usize(offset);
        let bytes = h.finish().to_ne_bytes();
        let take = (buf.len() - offset).min(bytes.len());
        buf[offset..offset + take].copy_from_slice(&bytes[..take]);
        offset += take;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_event_names_like_electron() {
        assert!(is_valid_event_name("app_opened"));
        assert!(is_valid_event_name("track_loaded"));
        assert!(is_valid_event_name("a1"));
        assert!(!is_valid_event_name("a"));
        assert!(!is_valid_event_name("AppOpened"));
        assert!(!is_valid_event_name("1event"));
        assert!(!is_valid_event_name("event-name"));
        assert!(!is_valid_event_name(&"a".repeat(65)));
    }

    #[test]
    fn sanitizes_and_clamps_properties() {
        let mut props = BTreeMap::new();
        props.insert("a".repeat(80), Value::String("x".repeat(200)));
        props.insert("count".into(), Value::from(42));
        props.insert("ok".into(), Value::Bool(true));
        props.insert("nested".into(), serde_json::json!({"ignored": 1}));
        let clean = sanitize_properties(&props);
        assert_eq!(clean.len(), 3);
        assert_eq!(clean.get(&"a".repeat(64)).and_then(|v| v.as_str()).map(str::len), Some(120));
        assert_eq!(clean.get("count").and_then(|v| v.as_i64()), Some(42));
        assert_eq!(clean.get("ok").and_then(|v| v.as_bool()), Some(true));
    }

    #[test]
    fn uuid_v4_has_valid_shape() {
        let id = generate_uuid_v4();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
    }

    #[test]
    fn reads_electron_telemetry_json() {
        let dir = std::env::temp_dir().join(format!("playhead-telemetry-test-{}", std::process::id()));
        let path = dir.join("telemetry.json");
        let _ = fs::create_dir_all(&dir);
        fs::write(
            &path,
            "{\n  \"anonymousId\": \"11111111-2222-4333-8444-555555555555\",\n  \"installedTracked\": true\n}\n",
        )
        .unwrap();
        let state = read_state(&path);
        assert_eq!(state.anonymous_id, "11111111-2222-4333-8444-555555555555");
        assert!(state.installed_tracked);
        let _ = fs::remove_dir_all(&dir);
    }
}
