//! Native Last.fm client: browser token auth, Now Playing updates, scrobbling, track loving,
//! and an offline retry queue (`lastfm.json` and `lastfm-queue.json`).
//!
//! All signed Last.fm API calls go through Playhead's Cloudflare Worker broker so the shared
//! secret never ships inside the desktop binary.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::broker;
use crate::error::{CoreError, Result};

const MAX_QUEUED_ACTIONS: usize = 500;
/// Minimum track duration (seconds) eligible for scrobbling per Last.fm guidelines.
pub const MIN_SCROBBLE_DURATION_SECS: f64 = 30.0;
/// Maximum play time (seconds) required before a track scrobbles (4 minutes).
pub const MAX_SCROBBLE_THRESHOLD_SECS: f64 = 240.0;

/// Metadata sent to Last.fm for Now Playing, scrobbling, and loving.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastFmTrackPayload {
    pub artist: String,
    pub track: String,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub duration: Option<u64>,
}

impl LastFmTrackPayload {
    /// Returns `None` if either artist or track title is blank.
    pub fn new(
        artist: &str,
        track: &str,
        album: Option<&str>,
        album_artist: Option<&str>,
        duration: f64,
    ) -> Option<Self> {
        let artist = artist.trim();
        let track = track.trim();
        if artist.is_empty() || track.is_empty() {
            return None;
        }
        let clean_opt = |value: Option<&str>| {
            value
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        let duration = if duration.is_finite() && duration > 0.0 {
            Some(duration.round() as u64)
        } else {
            None
        };
        Some(Self {
            artist: artist.to_string(),
            track: track.to_string(),
            album: clean_opt(album),
            album_artist: clean_opt(album_artist),
            duration,
        })
    }
}

/// Returns how many seconds a track must be played before scrobbling, or `None` if ineligible.
pub fn scrobble_threshold_secs(duration_secs: f64) -> Option<f64> {
    if !duration_secs.is_finite() || duration_secs < MIN_SCROBBLE_DURATION_SECS {
        return None;
    }
    listen_threshold_secs(duration_secs)
}

/// Shared half-track / four-minute rule before any service-specific eligibility checks.
pub fn listen_threshold_secs(duration_secs: f64) -> Option<f64> {
    (duration_secs.is_finite() && duration_secs > 0.0)
        .then(|| (duration_secs * 0.5).min(MAX_SCROBBLE_THRESHOLD_SECS))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LastFmStatus {
    pub configured: bool,
    pub connected: bool,
    pub username: Option<String>,
    pub pending_auth: bool,
    pub queued_actions: usize,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session: Option<StoredSession>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredSession {
    username: String,
    session_key: String,
    #[serde(default)]
    encrypted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QueuedActionKind {
    Scrobble,
    Love,
    Unlove,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedAction {
    pub kind: QueuedActionKind,
    pub artist: String,
    pub track: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album_artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthTokenResponse {
    token: String,
    auth_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionResponse {
    username: String,
    session_key: String,
}

#[derive(Deserialize)]
struct RequestResponse {
    ok: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    retryable: bool,
}

fn read_state(path: &Path) -> StoredState {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn write_state(path: &Path, state: &StoredState) -> Result<()> {
    broker::write_secret_json(path, state)
}

fn read_queue(path: &Path) -> Vec<QueuedAction> {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn write_queue(path: &Path, queue: &[QueuedAction]) -> Result<()> {
    broker::write_secret_json(path, &queue)
}

fn usable_session(state: &StoredState) -> Option<&StoredSession> {
    state.session.as_ref().filter(|s| !s.encrypted && !s.session_key.is_empty())
}

fn status_from(state: &StoredState, queue_len: usize) -> LastFmStatus {
    let encrypted_electron = state.session.as_ref().is_some_and(|s| s.encrypted);
    let session = usable_session(state);
    let last_error = if encrypted_electron && state.last_error.is_none() {
        Some("Session was created by Electron; reconnect Last.fm here.".into())
    } else {
        state.last_error.clone()
    };
    LastFmStatus {
        configured: true,
        connected: session.is_some(),
        username: session.map(|s| s.username.clone()),
        pending_auth: state.pending_token.is_some(),
        queued_actions: queue_len,
        last_error,
    }
}

/// Reads the current Last.fm connection status from disk.
pub fn load_status(state_path: &Path, queue_path: &Path) -> LastFmStatus {
    let state = read_state(state_path);
    let queue = read_queue(queue_path);
    status_from(&state, queue.len())
}

/// Requests a Last.fm auth token from the broker and returns `(auth_url, updated_status)`.
pub fn start_auth(state_path: &Path, queue_path: &Path) -> Result<(String, LastFmStatus)> {
    let queue_len = read_queue(queue_path).len();
    let response: AuthTokenResponse = match broker::post_json("/lastfm/auth-token", &json!({})) {
        Ok(resp) => resp,
        Err(error) => {
            let mut state = read_state(state_path);
            state.last_error = Some(error.to_string());
            let _ = write_state(state_path, &state);
            return Err(error);
        }
    };
    let mut state = read_state(state_path);
    state.pending_token = Some(response.token);
    state.last_error = None;
    write_state(state_path, &state)?;
    Ok((response.auth_url, status_from(&state, queue_len)))
}

/// Exchanges the pending auth token for a Last.fm session key and flushes any queued actions.
pub fn complete_auth(state_path: &Path, queue_path: &Path) -> Result<LastFmStatus> {
    let mut state = read_state(state_path);
    let Some(token) = state.pending_token.clone() else {
        return Err(CoreError::Other(
            "Start connecting to Last.fm before finishing.".into(),
        ));
    };
    let session_resp: SessionResponse =
        match broker::post_json("/lastfm/session", &json!({ "token": token })) {
            Ok(resp) => resp,
            Err(error) => {
                state.last_error = Some(error.to_string());
                let _ = write_state(state_path, &state);
                return Err(error);
            }
        };
    state.pending_token = None;
    state.last_error = None;
    state.session = Some(StoredSession {
        username: session_resp.username,
        session_key: session_resp.session_key,
        encrypted: false,
    });
    write_state(state_path, &state)?;
    let _ = flush_queue(state_path, queue_path);
    Ok(load_status(state_path, queue_path))
}

/// Clears a pending browser sign-in without disconnecting an existing session.
pub fn cancel_auth(state_path: &Path, queue_path: &Path) -> LastFmStatus {
    let mut state = read_state(state_path);
    state.pending_token = None;
    state.last_error = None;
    let _ = write_state(state_path, &state);
    load_status(state_path, queue_path)
}

/// Disconnects Last.fm and removes stored credentials and queued scrobbles.
pub fn disconnect(state_path: &Path, queue_path: &Path) -> LastFmStatus {
    let _ = fs::remove_file(state_path);
    let _ = fs::remove_file(queue_path);
    LastFmStatus {
        configured: true,
        ..Default::default()
    }
}

fn send_signed_request(params: Map<String, Value>) -> Result<RequestResponse> {
    broker::post_json("/lastfm/request", &json!({ "params": params }))
}

fn build_track_params(method: &str, session_key: &str, payload: &LastFmTrackPayload) -> Map<String, Value> {
    let mut params = Map::new();
    params.insert("method".into(), Value::String(method.into()));
    params.insert("sk".into(), Value::String(session_key.into()));
    params.insert("artist".into(), Value::String(payload.artist.clone()));
    params.insert("track".into(), Value::String(payload.track.clone()));
    if let Some(album) = &payload.album {
        params.insert("album".into(), Value::String(album.clone()));
    }
    if let Some(album_artist) = &payload.album_artist {
        params.insert("albumArtist".into(), Value::String(album_artist.clone()));
    }
    if let Some(duration) = payload.duration {
        params.insert("duration".into(), json!(duration));
    }
    params
}

fn action_to_params(action: &QueuedAction, session_key: &str) -> Map<String, Value> {
    let method = match action.kind {
        QueuedActionKind::Scrobble => "track.scrobble",
        QueuedActionKind::Love => "track.love",
        QueuedActionKind::Unlove => "track.unlove",
    };
    let mut params = Map::new();
    params.insert("method".into(), Value::String(method.into()));
    params.insert("sk".into(), Value::String(session_key.into()));
    params.insert("artist".into(), Value::String(action.artist.clone()));
    params.insert("track".into(), Value::String(action.track.clone()));
    if matches!(action.kind, QueuedActionKind::Scrobble) {
        if let Some(album) = &action.album {
            params.insert("album".into(), Value::String(album.clone()));
        }
        if let Some(album_artist) = &action.album_artist {
            params.insert("albumArtist".into(), Value::String(album_artist.clone()));
        }
        if let Some(duration) = action.duration {
            params.insert("duration".into(), json!(duration));
        }
        let ts = action.timestamp.unwrap_or_else(unix_now);
        params.insert("timestamp".into(), json!(ts));
    }
    params
}

fn enqueue_action(queue: &mut Vec<QueuedAction>, action: QueuedAction) {
    if matches!(action.kind, QueuedActionKind::Love | QueuedActionKind::Unlove) {
        queue.retain(|existing| {
            !(matches!(existing.kind, QueuedActionKind::Love | QueuedActionKind::Unlove)
                && existing.artist.eq_ignore_ascii_case(&action.artist)
                && existing.track.eq_ignore_ascii_case(&action.track))
        });
    }
    queue.push(action);
    if queue.len() > MAX_QUEUED_ACTIONS {
        let drain_count = queue.len() - MAX_QUEUED_ACTIONS;
        queue.drain(0..drain_count);
    }
}

/// Sends `track.updateNowPlaying` if connected. Failures are non-fatal and never queued.
pub fn update_now_playing(state_path: &Path, payload: &LastFmTrackPayload) -> Result<()> {
    let state = read_state(state_path);
    let Some(session) = usable_session(&state) else {
        return Ok(());
    };
    let params = build_track_params("track.updateNowPlaying", &session.session_key, payload);
    let response = send_signed_request(params)?;
    if !response.ok {
        return Err(CoreError::Other(
            response
                .error
                .unwrap_or_else(|| "Last.fm Now Playing update failed.".into()),
        ));
    }
    Ok(())
}

/// Scrobbles a track (or queues it on transient failure) and flushes any backlog.
/// Returns the remaining queue length.
pub fn scrobble(
    state_path: &Path,
    queue_path: &Path,
    payload: &LastFmTrackPayload,
    timestamp: u64,
) -> Result<usize> {
    let action = QueuedAction {
        kind: QueuedActionKind::Scrobble,
        artist: payload.artist.clone(),
        track: payload.track.clone(),
        album: payload.album.clone(),
        album_artist: payload.album_artist.clone(),
        duration: payload.duration,
        timestamp: Some(timestamp),
    };
    send_or_queue(state_path, queue_path, action)
}

/// Sends `track.love` or `track.unlove` (queueing on transient failure).
pub fn set_love(
    state_path: &Path,
    queue_path: &Path,
    payload: &LastFmTrackPayload,
    loved: bool,
) -> Result<usize> {
    let action = QueuedAction {
        kind: if loved {
            QueuedActionKind::Love
        } else {
            QueuedActionKind::Unlove
        },
        artist: payload.artist.clone(),
        track: payload.track.clone(),
        album: None,
        album_artist: None,
        duration: None,
        timestamp: None,
    };
    send_or_queue(state_path, queue_path, action)
}

fn send_or_queue(state_path: &Path, queue_path: &Path, action: QueuedAction) -> Result<usize> {
    let state = read_state(state_path);
    let Some(session) = usable_session(&state) else {
        return Ok(read_queue(queue_path).len());
    };
    let params = action_to_params(&action, &session.session_key);
    match send_signed_request(params) {
        Ok(resp) if resp.ok => {
            let _ = flush_queue(state_path, queue_path);
            Ok(read_queue(queue_path).len())
        }
        Ok(resp) if resp.retryable => {
            let mut queue = read_queue(queue_path);
            enqueue_action(&mut queue, action);
            write_queue(queue_path, &queue)?;
            Ok(queue.len())
        }
        Ok(resp) => Err(CoreError::Other(
            resp.error
                .unwrap_or_else(|| "Last.fm request was rejected.".into()),
        )),
        Err(_) => {
            // Network/offline error: queue for retry later.
            let mut queue = read_queue(queue_path);
            enqueue_action(&mut queue, action);
            write_queue(queue_path, &queue)?;
            Ok(queue.len())
        }
    }
}

/// Retries queued scrobbles and love/unlove actions in order.
pub fn flush_queue(state_path: &Path, queue_path: &Path) -> Result<usize> {
    let state = read_state(state_path);
    let Some(session) = usable_session(&state) else {
        return Ok(read_queue(queue_path).len());
    };
    let queue = read_queue(queue_path);
    if queue.is_empty() {
        return Ok(0);
    }
    let mut remaining = Vec::new();
    let mut iter = queue.into_iter();
    while let Some(action) = iter.next() {
        let params = action_to_params(&action, &session.session_key);
        match send_signed_request(params) {
            Ok(resp) if resp.ok => {}
            Ok(resp) if !resp.retryable => {
                // Drop permanently rejected items so they don't block the queue.
            }
            Ok(_) | Err(_) => {
                remaining.push(action);
                remaining.extend(iter);
                break;
            }
        }
    }
    write_queue(queue_path, &remaining)?;
    Ok(remaining.len())
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrobble_threshold_follows_lastfm_rules() {
        assert_eq!(scrobble_threshold_secs(29.0), None);
        assert_eq!(scrobble_threshold_secs(30.0), Some(15.0));
        assert_eq!(scrobble_threshold_secs(200.0), Some(100.0));
        assert_eq!(scrobble_threshold_secs(600.0), Some(240.0));
    }

    #[test]
    fn enqueue_collapses_duplicate_love_unlove_for_same_track() {
        let mut queue = Vec::new();
        enqueue_action(
            &mut queue,
            QueuedAction {
                kind: QueuedActionKind::Love,
                artist: "Subp Yao".into(),
                track: "Once".into(),
                album: None,
                album_artist: None,
                duration: None,
                timestamp: None,
            },
        );
        enqueue_action(
            &mut queue,
            QueuedAction {
                kind: QueuedActionKind::Scrobble,
                artist: "Subp Yao".into(),
                track: "Once".into(),
                album: None,
                album_artist: None,
                duration: Some(143),
                timestamp: Some(1_700_000_000),
            },
        );
        enqueue_action(
            &mut queue,
            QueuedAction {
                kind: QueuedActionKind::Unlove,
                artist: "subp yao".into(),
                track: "once".into(),
                album: None,
                album_artist: None,
                duration: None,
                timestamp: None,
            },
        );
        assert_eq!(queue.len(), 2);
        assert_eq!(queue[0].kind, QueuedActionKind::Scrobble);
        assert_eq!(queue[1].kind, QueuedActionKind::Unlove);
    }

    #[test]
    fn encrypted_electron_session_prompts_reconnect() {
        let state = StoredState {
            pending_token: None,
            session: Some(StoredSession {
                username: "edin".into(),
                session_key: "encrypted-blob".into(),
                encrypted: true,
            }),
            last_error: None,
        };
        let status = status_from(&state, 0);
        assert!(!status.connected);
        assert!(status.last_error.is_some());
    }
}
