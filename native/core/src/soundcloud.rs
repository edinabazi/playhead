//! Native SoundCloud OAuth (PKCE via the integrations broker) and API client:
//! account auth, token refresh, collections, tracks, artwork URLs, and stream resolution
//! (supporting progressive HTTP audio directly and HLS `.m3u8` segment assembly as fallback).

use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::json;
use url::Url;

use crate::broker;
use crate::error::{CoreError, Result};
use crate::http_client::{self, HttpRequest};

#[path = "soundcloud_social.rs"]
mod social;
pub use social::*;

const API_ROOT: &str = "https://api.soundcloud.com";
const PENDING_AUTH_TIMEOUT_MS: u64 = 15 * 60 * 1000;
const REFRESH_MARGIN_MS: u64 = 60 * 1000;
const MAX_PAGES: usize = 15;
const API_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SoundCloudStatus {
    pub configured: bool,
    pub connected: bool,
    pub username: Option<String>,
    pub pending_auth: bool,
    pub last_error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundCloudCollectionKind {
    Tracks,
    Playlists,
    Feed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundCloudCollection {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub track_count: Option<u64>,
    pub kind: SoundCloudCollectionKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundCloudTranscoding {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(default)]
    pub snipped: bool,
}

/// Decoded SoundCloud track ready to be mapped into `playhead_model::records::LibraryTrack`.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundCloudTrackRecord {
    pub id: u64,
    pub urn: Option<String>,
    pub title: String,
    pub artist: String,
    pub duration_secs: f64,
    pub permalink_url: Option<String>,
    pub stream_url: Option<String>,
    pub track_authorization: Option<String>,
    pub transcodings: Vec<SoundCloudTranscoding>,
    pub streamable: bool,
    pub access: Option<String>,
    pub artwork_url: Option<String>,
    pub waveform_url: Option<String>,
    pub username: Option<String>,
}

/// Result of resolving a SoundCloud track for playback.
#[derive(Clone, Debug)]
pub enum ResolvedStream {
    /// Progressive HTTP(S) audio URL playable directly by Symphonia or AVPlayer.
    Url {
        url: String,
        headers: Vec<(String, String)>,
        /// SoundCloud's 30-second preview, played only when it offers this account nothing more
        /// (Go+ and region-locked tracks).
        preview: bool,
    },
    /// Assembled local audio file (used when SoundCloud only provides an HLS `.m3u8` stream).
    LocalFile(PathBuf),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_code_verifier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_started_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session: Option<StoredSession>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredSession {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    user_id: Option<u64>,
    access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refresh_token: Option<String>,
    expires_at: u64,
    #[serde(default)]
    encrypted: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthUrlResponse {
    auth_url: String,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
}

#[derive(Deserialize)]
struct ApiUser {
    #[serde(default)]
    id: Option<u64>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    avatar_url: Option<String>,
}

#[derive(Deserialize)]
struct ApiTranscodingFormat {
    #[serde(default)]
    protocol: Option<String>,
    #[serde(default)]
    mime_type: Option<String>,
}

#[derive(Deserialize)]
struct ApiTranscoding {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    preset: Option<String>,
    #[serde(default)]
    snipped: Option<bool>,
    #[serde(default)]
    format: Option<ApiTranscodingFormat>,
}

#[derive(Deserialize)]
struct ApiMedia {
    #[serde(default)]
    transcodings: Vec<ApiTranscoding>,
}

#[derive(Deserialize)]
struct ApiTrack {
    #[serde(default)]
    id: Option<u64>,
    #[serde(default)]
    urn: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    permalink_url: Option<String>,
    #[serde(default)]
    artwork_url: Option<String>,
    #[serde(default)]
    waveform_url: Option<String>,
    #[serde(default)]
    stream_url: Option<String>,
    #[serde(default)]
    track_authorization: Option<String>,
    #[serde(default)]
    streamable: Option<bool>,
    #[serde(default)]
    access: Option<String>,
    #[serde(default)]
    user: Option<ApiUser>,
    #[serde(default)]
    media: Option<ApiMedia>,
}

#[derive(Deserialize)]
struct ApiPlaylist {
    #[serde(default)]
    id: Option<u64>,
    #[serde(default)]
    urn: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    track_count: Option<u64>,
    #[serde(default)]
    user: Option<ApiUser>,
    #[serde(default)]
    tracks: Option<Vec<ApiTrack>>,
}

#[derive(Deserialize)]
struct StreamResponse {
    #[serde(default)]
    http_mp3_128_url: Option<String>,
    #[serde(default)]
    hls_mp3_128_url: Option<String>,
    #[serde(default)]
    hls_aac_160_url: Option<String>,
    #[serde(default)]
    hls_aac_96_url: Option<String>,
    #[serde(default)]
    hls_opus_64_url: Option<String>,
    #[serde(default)]
    preview_mp3_128_url: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    location: Option<String>,
    #[serde(default)]
    collection: Option<Vec<ApiTranscoding>>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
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

fn usable_session(state: &StoredState) -> Option<&StoredSession> {
    state
        .session
        .as_ref()
        .filter(|s| !s.encrypted && !s.access_token.is_empty())
}

fn is_auth_pending(state: &StoredState) -> bool {
    let Some(_) = &state.pending_state else {
        return false;
    };
    let Some(started_at) = state.pending_started_at else {
        return false;
    };
    now_ms().saturating_sub(started_at) < PENDING_AUTH_TIMEOUT_MS
}

fn status_from(state: &StoredState) -> SoundCloudStatus {
    let encrypted_electron = state.session.as_ref().is_some_and(|s| s.encrypted);
    let session = usable_session(state);
    let last_error = if encrypted_electron && state.last_error.is_none() {
        Some("Session was created by Electron; reconnect SoundCloud here.".into())
    } else {
        state.last_error.clone()
    };
    SoundCloudStatus {
        configured: true,
        connected: session.is_some(),
        username: session.and_then(|s| s.username.clone()),
        pending_auth: is_auth_pending(state),
        last_error,
    }
}

/// Reads the current SoundCloud connection status from disk.
pub fn load_status(state_path: &Path) -> SoundCloudStatus {
    status_from(&read_state(state_path))
}

/// Generates PKCE credentials, requests the authorize URL from the broker, and returns
/// `(auth_url, updated_status)`.
pub fn start_auth(state_path: &Path) -> Result<(String, SoundCloudStatus)> {
    let pending_state = random_base64url(18)?;
    let pending_verifier = random_base64url(48)?;
    let code_challenge = create_code_challenge(&pending_verifier);

    let mut state = read_state(state_path);
    state.pending_state = Some(pending_state.clone());
    state.pending_code_verifier = Some(pending_verifier);
    state.pending_started_at = Some(now_ms());
    state.last_error = None;
    write_state(state_path, &state)?;

    let response: AuthUrlResponse = match broker::post_json(
        "/soundcloud/auth-url",
        &json!({
            "state": pending_state,
            "codeChallenge": code_challenge,
        }),
    ) {
        Ok(resp) => resp,
        Err(error) => {
            state.pending_state = None;
            state.pending_code_verifier = None;
            state.pending_started_at = None;
            state.last_error = Some(error.to_string());
            let _ = write_state(state_path, &state);
            return Err(error);
        }
    };

    Ok((response.auth_url, status_from(&state)))
}

/// Parses a `playhead://soundcloud/callback?code=...&state=...` URL, query string, or bare code.
pub fn parse_callback_input(input: &str) -> Result<(String, Option<String>)> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(CoreError::Other(
            "Paste the SoundCloud callback URL or authorization code.".into(),
        ));
    }

    // Full URL (playhead://..., http://..., https://...)
    if let Ok(parsed) = Url::parse(trimmed) {
        let mut code = None;
        let mut state = None;
        let mut oauth_error = None;
        let mut error_description = None;
        for (k, v) in parsed.query_pairs() {
            match k.as_ref() {
                "code" if !v.is_empty() => code = Some(v.into_owned()),
                "state" if !v.is_empty() => state = Some(v.into_owned()),
                "error" if !v.is_empty() => oauth_error = Some(v.into_owned()),
                "error_description" if !v.is_empty() => error_description = Some(v.into_owned()),
                _ => {}
            }
        }
        if let Some(err) = error_description.or(oauth_error) {
            return Err(CoreError::Other(format!("SoundCloud sign-in error: {err}")));
        }
        if let Some(code) = code {
            return Ok((code, state));
        }
        return Err(CoreError::Other(
            "Callback URL did not contain an authorization code.".into(),
        ));
    }

    // Bare query string (`code=...&state=...`)
    if trimmed.contains("code=") {
        let synthetic = format!("playhead://soundcloud/callback?{}", trimmed.trim_start_matches('?'));
        return parse_callback_input(&synthetic);
    }

    // Plain authorization code pasted directly
    Ok((trimmed.to_string(), None))
}

/// Exchanges the OAuth authorization code (or callback URL) for a SoundCloud session.
pub fn complete_auth(state_path: &Path, callback_or_code: &str) -> Result<SoundCloudStatus> {
    let mut state = read_state(state_path);
    if !is_auth_pending(&state) {
        return Err(CoreError::Other(
            "Start connecting to SoundCloud before completing sign-in.".into(),
        ));
    }
    let (code, returned_state) = match parse_callback_input(callback_or_code) {
        Ok(parsed) => parsed,
        Err(error) => {
            state.last_error = Some(error.to_string());
            let _ = write_state(state_path, &state);
            return Err(error);
        }
    };
    if let Some(ref returned) = returned_state {
        if state.pending_state.as_deref() != Some(returned.as_str()) {
            let msg = "SoundCloud sign-in state did not match.".to_string();
            state.last_error = Some(msg.clone());
            let _ = write_state(state_path, &state);
            return Err(CoreError::Other(msg));
        }
    }
    let verifier = state.pending_code_verifier.clone().unwrap_or_default();
    let token: TokenResponse = match broker::post_json(
        "/soundcloud/token",
        &json!({
            "grantType": "authorization_code",
            "code": code,
            "codeVerifier": verifier,
        }),
    ) {
        Ok(resp) => resp,
        Err(error) => {
            // Authorization codes are single-use, so clear pending state after a failed exchange.
            state.pending_state = None;
            state.pending_code_verifier = None;
            state.pending_started_at = None;
            state.last_error = Some(error.to_string());
            let _ = write_state(state_path, &state);
            return Err(error);
        }
    };

    let expires_in_ms = token.expires_in.unwrap_or(3600).saturating_mul(1000);
    let me = fetch_me(&token.access_token).ok();
    let new_state = StoredState {
        pending_state: None,
        pending_code_verifier: None,
        pending_started_at: None,
        session: Some(StoredSession {
            username: me.as_ref().and_then(|u| u.username.clone()),
            user_id: me.as_ref().and_then(|u| u.id),
            access_token: token.access_token,
            refresh_token: token.refresh_token,
            expires_at: now_ms().saturating_add(expires_in_ms),
            encrypted: false,
        }),
        last_error: None,
    };
    write_state(state_path, &new_state)?;
    Ok(status_from(&new_state))
}

/// Cancels a pending SoundCloud sign-in.
pub fn cancel_auth(state_path: &Path) -> SoundCloudStatus {
    let mut state = read_state(state_path);
    state.pending_state = None;
    state.pending_code_verifier = None;
    state.pending_started_at = None;
    state.last_error = None;
    let _ = write_state(state_path, &state);
    status_from(&state)
}

/// Disconnects SoundCloud and removes the stored session.
pub fn disconnect(state_path: &Path) -> SoundCloudStatus {
    let _ = fs::remove_file(state_path);
    SoundCloudStatus {
        configured: true,
        ..Default::default()
    }
}

fn fetch_me(access_token: &str) -> Result<ApiUser> {
    let req = HttpRequest::get(format!("{API_ROOT}/me"))
        .header("Accept", "application/json; charset=utf-8")
        .header("Authorization", format!("OAuth {access_token}"))
        .timeout(API_TIMEOUT);
    let resp = http_client::send(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(CoreError::Other(format!(
            "SoundCloud /me failed with HTTP {}",
            resp.status
        )));
    }
    serde_json::from_slice(&resp.body)
        .map_err(|error| CoreError::Other(format!("Invalid SoundCloud /me response: {error}")))
}

fn refresh_session(state_path: &Path, force: bool) -> Result<String> {
    let mut state = read_state(state_path);
    let Some(session) = usable_session(&state).cloned() else {
        return Err(CoreError::Other("SoundCloud is not connected.".into()));
    };
    if !force && session.expires_at > now_ms().saturating_add(REFRESH_MARGIN_MS) {
        return Ok(session.access_token);
    }
    let Some(refresh_token) = session.refresh_token.clone().filter(|s| !s.is_empty()) else {
        if !force {
            return Ok(session.access_token);
        }
        return Err(CoreError::Other(
            "SoundCloud session expired; please reconnect.".into(),
        ));
    };
    let token: TokenResponse = broker::post_json(
        "/soundcloud/token",
        &json!({
            "grantType": "refresh_token",
            "refreshToken": refresh_token,
        }),
    )?;
    let expires_in_ms = token.expires_in.unwrap_or(3600).saturating_mul(1000);
    let updated = StoredSession {
        username: session.username,
        user_id: session.user_id,
        access_token: token.access_token.clone(),
        refresh_token: token.refresh_token.or(Some(refresh_token)),
        expires_at: now_ms().saturating_add(expires_in_ms),
        encrypted: false,
    };
    state.session = Some(updated);
    state.last_error = None;
    write_state(state_path, &state)?;
    Ok(token.access_token)
}

fn api_get_json<T: serde::de::DeserializeOwned>(state_path: &Path, path_or_url: &str) -> Result<T> {
    let url = if path_or_url.starts_with("http://") || path_or_url.starts_with("https://") {
        path_or_url.to_string()
    } else {
        format!("{API_ROOT}{path_or_url}")
    };
    let mut token = refresh_session(state_path, false)?;
    for attempt in 0..2 {
        let req = HttpRequest::get(&url)
            .header("Accept", "application/json; charset=utf-8")
            .header("Authorization", format!("OAuth {token}"))
            .timeout(API_TIMEOUT);
        let resp = http_client::send(&req)?;
        if resp.status == 401 && attempt == 0 {
            token = refresh_session(state_path, true)?;
            continue;
        }
        if !(200..300).contains(&resp.status) {
            return Err(CoreError::Other(format!(
                "SoundCloud API returned HTTP {}",
                resp.status
            )));
        }
        return serde_json::from_slice(&resp.body)
            .map_err(|error| CoreError::Other(format!("Invalid SoundCloud JSON: {error}")));
    }
    Err(CoreError::Other("SoundCloud authentication expired.".into()))
}

fn api_get_all_pages<T: serde::de::DeserializeOwned>(
    state_path: &Path,
    path: &str,
) -> Result<Vec<T>> {
    let separator = if path.contains('?') { '&' } else { '?' };
    let mut next_url = Some(format!(
        "{API_ROOT}{path}{separator}linked_partitioning=1&limit=200"
    ));
    let mut items = Vec::new();
    for _ in 0..MAX_PAGES {
        let Some(url) = next_url.take() else {
            break;
        };
        let value: serde_json::Value = api_get_json(state_path, &url)?;
        if let Some(array) = value.as_array() {
            for entry in array {
                if let Ok(item) = serde_json::from_value::<T>(entry.clone()) {
                    items.push(item);
                }
            }
            break;
        }
        if let Some(collection) = value.get("collection").and_then(|v| v.as_array()) {
            for entry in collection {
                // `/me/feed` wraps items inside `{ origin: track }` or `{ track: track }`.
                let candidate = entry
                    .get("origin")
                    .or_else(|| entry.get("track"))
                    .unwrap_or(entry);
                if let Ok(item) = serde_json::from_value::<T>(candidate.clone()) {
                    items.push(item);
                }
            }
        }
        next_url = value
            .get("next_href")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    Ok(items)
}

fn playlist_resource_id(playlist: &ApiPlaylist) -> Option<String> {
    playlist
        .urn
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| playlist.id.map(|id| id.to_string()))
}

/// Lists the user's visible SoundCloud sidebar collections (playlists + built-in feeds).
pub fn get_collections(
    state_path: &Path,
    visible_collections: &[String],
) -> Result<Vec<SoundCloudCollection>> {
    let visible: HashSet<&str> = visible_collections.iter().map(String::as_str).collect();
    let mut collections = Vec::new();

    if visible.contains("playlists") {
        let playlists: Vec<ApiPlaylist> = api_get_all_pages(state_path, "/me/playlists")?;
        for playlist in playlists {
            let Some(resource_id) = playlist_resource_id(&playlist) else {
                continue;
            };
            collections.push(SoundCloudCollection {
                id: format!("playlist:{resource_id}"),
                title: playlist
                    .title
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "Untitled Playlist".into()),
                subtitle: playlist.user.and_then(|u| u.username),
                track_count: playlist.track_count,
                kind: SoundCloudCollectionKind::Tracks,
            });
        }
    }
    if visible.contains("liked-tracks") {
        collections.push(SoundCloudCollection {
            id: "liked-tracks".into(),
            title: "Loved Tracks".into(),
            subtitle: None,
            track_count: None,
            kind: SoundCloudCollectionKind::Tracks,
        });
    }
    if visible.contains("liked-playlists") {
        collections.push(SoundCloudCollection {
            id: "liked-playlists".into(),
            title: "Liked Playlists".into(),
            subtitle: None,
            track_count: None,
            kind: SoundCloudCollectionKind::Playlists,
        });
    }
    if visible.contains("uploads") {
        collections.push(SoundCloudCollection {
            id: "uploads".into(),
            title: "Uploads".into(),
            subtitle: None,
            track_count: None,
            kind: SoundCloudCollectionKind::Tracks,
        });
    }
    if visible.contains("reposted-tracks") {
        collections.push(SoundCloudCollection {
            id: "reposted-tracks".into(),
            title: "Reposted Tracks".into(),
            subtitle: None,
            track_count: None,
            kind: SoundCloudCollectionKind::Tracks,
        });
    }
    if visible.contains("reposted-playlists") {
        collections.push(SoundCloudCollection {
            id: "reposted-playlists".into(),
            title: "Reposted Playlists".into(),
            subtitle: None,
            track_count: None,
            kind: SoundCloudCollectionKind::Playlists,
        });
    }
    if visible.contains("feed") {
        collections.push(SoundCloudCollection {
            id: "feed".into(),
            title: "Following Feed".into(),
            subtitle: None,
            track_count: None,
            kind: SoundCloudCollectionKind::Feed,
        });
    }

    Ok(collections)
}

fn upgrade_artwork_url(raw: Option<String>) -> Option<String> {
    let url = raw?.trim().to_string();
    if url.is_empty() {
        return None;
    }
    if let Some(pos) = url.rfind("-large.") {
        let mut upgraded = String::with_capacity(url.len() + 4);
        upgraded.push_str(&url[..pos]);
        upgraded.push_str("-t500x500.");
        upgraded.push_str(&url[pos + "-large.".len()..]);
        return Some(upgraded);
    }
    Some(url)
}

fn map_api_track(track: ApiTrack) -> Option<SoundCloudTrackRecord> {
    let id = track.id?;
    let title = track
        .title
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Untitled".into());
    let username = track.user.as_ref().and_then(|u| u.username.clone());
    let artist = username.clone().unwrap_or_else(|| "SoundCloud".into());
    let artwork_url = upgrade_artwork_url(
        track
            .artwork_url
            .or_else(|| track.user.as_ref().and_then(|u| u.avatar_url.clone())),
    );
    let duration_secs = (track.duration.unwrap_or(0.0) / 1000.0).max(0.0).round();
    let transcodings = track
        .media
        .map(|m| {
            m.transcodings
                .into_iter()
                .filter_map(|t| {
                    let url = t.url?;
                    Some(SoundCloudTranscoding {
                        url,
                        protocol: t.format.as_ref().and_then(|f| f.protocol.clone()),
                        mime_type: t.format.as_ref().and_then(|f| f.mime_type.clone()),
                        preset: t.preset,
                        snipped: t.snipped.unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(SoundCloudTrackRecord {
        id,
        urn: track.urn,
        title,
        artist,
        duration_secs,
        permalink_url: track.permalink_url,
        stream_url: track.stream_url,
        track_authorization: track.track_authorization,
        transcodings,
        streamable: track.streamable.unwrap_or(true),
        access: track.access,
        artwork_url,
        waveform_url: track.waveform_url,
        username,
    })
}

fn get_playlist_tracks(state_path: &Path, playlist_id: &str) -> Result<Vec<SoundCloudTrackRecord>> {
    let encoded = percent_encode_segment(playlist_id);
    if let Ok(tracks) = api_get_all_pages::<ApiTrack>(
        state_path,
        &format!("/playlists/{encoded}/tracks?access=playable,preview,blocked"),
    ) {
        let mapped: Vec<_> = tracks.into_iter().filter_map(map_api_track).collect();
        if !mapped.is_empty() {
            return Ok(mapped);
        }
    }
    let playlist: ApiPlaylist = api_get_json(state_path, &format!("/playlists/{encoded}"))?;
    let mut full = Vec::new();
    let mut stub_ids = Vec::new();
    for track in playlist.tracks.unwrap_or_default() {
        if track.title.as_deref().is_some_and(|t| !t.is_empty()) {
            if let Some(mapped) = map_api_track(track) {
                full.push(mapped);
            }
        } else if let Some(id) = track.id {
            stub_ids.push(id.to_string());
        }
    }
    if !stub_ids.is_empty() {
        for chunk in stub_ids.chunks(50) {
            let ids_param = chunk.join(",");
            if let Ok(loaded) = api_get_all_pages::<ApiTrack>(
                state_path,
                &format!("/tracks?ids={ids_param}&access=playable,preview,blocked"),
            ) {
                full.extend(loaded.into_iter().filter_map(map_api_track));
            }
        }
    }
    Ok(full)
}

/// Fetches tracks for a given SoundCloud sidebar collection id.
pub fn get_collection_tracks(
    state_path: &Path,
    collection_id: &str,
) -> Result<Vec<SoundCloudTrackRecord>> {
    if let Some(playlist_id) = collection_id.strip_prefix("playlist:") {
        return get_playlist_tracks(state_path, playlist_id);
    }
    match collection_id {
        "liked-tracks" => Ok(api_get_all_pages::<ApiTrack>(state_path, "/me/likes/tracks")?
            .into_iter()
            .filter_map(map_api_track)
            .collect()),
        "uploads" => Ok(api_get_all_pages::<ApiTrack>(state_path, "/me/tracks")?
            .into_iter()
            .filter_map(map_api_track)
            .collect()),
        "reposted-tracks" => Ok(
            api_get_all_pages::<ApiTrack>(state_path, "/me/reposts/tracks")?
                .into_iter()
                .filter_map(map_api_track)
                .collect(),
        ),
        "feed" => Ok(api_get_all_pages::<ApiTrack>(state_path, "/me/feed")?
            .into_iter()
            .filter_map(map_api_track)
            .collect()),
        "liked-playlists" => {
            let playlists: Vec<ApiPlaylist> =
                api_get_all_pages(state_path, "/me/likes/playlists")?;
            let mut tracks = Vec::new();
            for playlist in playlists {
                if let Some(rid) = playlist_resource_id(&playlist) {
                    if let Ok(list) = get_playlist_tracks(state_path, &rid) {
                        tracks.extend(list);
                    }
                }
            }
            Ok(tracks)
        }
        "reposted-playlists" => {
            let playlists: Vec<ApiPlaylist> =
                api_get_all_pages(state_path, "/me/reposts/playlists")?;
            let mut tracks = Vec::new();
            for playlist in playlists {
                if let Some(rid) = playlist_resource_id(&playlist) {
                    if let Ok(list) = get_playlist_tracks(state_path, &rid) {
                        tracks.extend(list);
                    }
                }
            }
            Ok(tracks)
        }
        _ => Ok(Vec::new()),
    }
}

/// Resolves a SoundCloud track into a playable HTTP URL (preferring progressive MP3 for direct
/// Symphonia streaming) or an assembled local audio file if only HLS is available.
pub fn resolve_stream(
    state_path: &Path,
    track_id_or_urn: &str,
    stream_url: Option<&str>,
    track_authorization: Option<&str>,
    transcodings: &[SoundCloudTranscoding],
) -> Result<ResolvedStream> {
    // A track already downloaded in full plays from disk, without asking SoundCloud again.
    if let Some(path) = cached_full_stream(track_id_or_urn) {
        return Ok(ResolvedStream::LocalFile(path));
    }
    let token = refresh_session(state_path, false)?;
    let candidates = stream_candidates(track_id_or_urn, stream_url, transcodings);

    let mut seen = HashSet::new();
    let mut hls_fallback: Option<String> = None;
    let mut last_err = None;
    let mut preview: Option<String> = None;
    let mut saw_preview = false;

    for endpoint in candidates {
        if !seen.insert(endpoint.clone()) {
            continue;
        }
        match resolve_stream_endpoint(&endpoint, &token, track_authorization) {
            Ok(Some(resolved_url)) => {
                // A 30-second preview is never the track: keep looking for the full stream
                // (usually HLS now that SoundCloud serves few full progressive MP3s).
                if is_preview_url(&resolved_url) {
                    saw_preview = true;
                    if preview.is_none() && !is_hls_url(&resolved_url) {
                        preview = Some(resolved_url);
                    }
                    continue;
                }
                if is_hls_url(&resolved_url) {
                    if hls_fallback.is_none() {
                        hls_fallback = Some(resolved_url);
                    }
                    continue;
                }
                return Ok(url_stream(resolved_url, &token, false));
            }
            Ok(None) => {}
            Err(err) => last_err = Some(err),
        }
    }

    if let Some(hls_url) = hls_fallback {
        let local_path = download_hls_to_temp(track_id_or_urn, &hls_url, &token)?;
        return Ok(ResolvedStream::LocalFile(local_path));
    }

    // SoundCloud offers this account only the 30-second preview: play it, marked as one, the way
    // SoundCloud's own player does.
    if let Some(url) = preview {
        return Ok(url_stream(url, &token, true));
    }
    if saw_preview {
        return Err(CoreError::Other(
            "SoundCloud only offers a 30-second preview of this track.".into(),
        ));
    }

    Err(last_err.unwrap_or_else(|| {
        CoreError::Other("SoundCloud did not provide a playable stream for this track.".into())
    }))
}

/// A progressive stream, with the OAuth token when the URL is SoundCloud's API.
fn url_stream(url: String, access_token: &str, preview: bool) -> ResolvedStream {
    let headers = if is_soundcloud_api_url(&url) {
        vec![("Authorization".into(), format!("OAuth {access_token}"))]
    } else {
        Vec::new()
    };
    ResolvedStream::Url {
        url,
        headers,
        preview,
    }
}

/// The endpoints to try for a track's stream, best first: the `/streams` API, then the track's
/// full (not snipped) progressive and HLS transcodings around its `stream_url`. Snipped
/// transcodings are SoundCloud's 30-second previews and are left out.
fn stream_candidates(
    track_id_or_urn: &str,
    stream_url: Option<&str>,
    transcodings: &[SoundCloudTranscoding],
) -> Vec<String> {
    fn full(transcodings: &[SoundCloudTranscoding], protocol: &str) -> Vec<String> {
        transcodings
            .iter()
            .filter(|t| !t.snipped && !is_preview_url(&t.url))
            .filter(|t| t.protocol.as_deref() == Some(protocol))
            .map(|t| t.url.clone())
            .collect()
    }
    let mut candidates = vec![format!(
        "{API_ROOT}/tracks/{}/streams",
        percent_encode_segment(track_id_or_urn)
    )];
    candidates.extend(full(transcodings, "progressive"));
    candidates.extend(stream_url.filter(|u| !u.is_empty()).map(str::to_string));
    candidates.extend(full(transcodings, "hls"));
    candidates
}

fn resolve_stream_endpoint(
    endpoint: &str,
    access_token: &str,
    track_authorization: Option<&str>,
) -> Result<Option<String>> {
    let url = append_track_authorization(endpoint, track_authorization);
    let req = HttpRequest::get(&url)
        .header("Accept", "application/json; charset=utf-8")
        .header("Authorization", format!("OAuth {access_token}"))
        .timeout(API_TIMEOUT);
    let resp = http_client::send(&req)?;
    let content_type = resp
        .header("content-type")
        .unwrap_or("")
        .to_ascii_lowercase();
    if (200..300).contains(&resp.status)
        && (content_type.starts_with("audio/")
            || content_type.contains("mpegurl")
            || content_type.contains("octet-stream"))
    {
        return Ok(Some(url));
    }
    if !(200..300).contains(&resp.status) {
        return Err(CoreError::Other(format!(
            "SoundCloud stream request returned HTTP {}",
            resp.status
        )));
    }
    let data: StreamResponse = serde_json::from_slice(&resp.body).map_err(|error| {
        CoreError::Other(format!("Invalid SoundCloud stream JSON: {error}"))
    })?;
    let chosen = choose_progressive_first(&data);
    // If the chosen URL is still a SoundCloud API transcoding endpoint, resolve one hop further.
    if let Some(ref next) = chosen {
        if is_soundcloud_api_url(next) && next != endpoint {
            return resolve_stream_endpoint(next, access_token, track_authorization);
        }
    }
    Ok(chosen)
}

fn choose_progressive_first(data: &StreamResponse) -> Option<String> {
    let mut collection_progressive = Vec::new();
    let mut collection_hls = Vec::new();
    if let Some(items) = &data.collection {
        for item in items {
            let Some(url) = item.url.as_ref().filter(|u| !u.is_empty()) else {
                continue;
            };
            let is_prog = item
                .format
                .as_ref()
                .and_then(|f| f.protocol.as_deref())
                == Some("progressive");
            if is_prog {
                collection_progressive.push((item.snipped.unwrap_or(false), url.clone()));
            } else {
                collection_hls.push((item.snipped.unwrap_or(false), url.clone()));
            }
        }
    }
    // 1. Non-preview progressive MP3 / HTTP audio (plays natively in Symphonia with seeking).
    let progressive_candidates: Vec<Option<&str>> = vec![
        data.http_mp3_128_url.as_deref(),
        data.url.as_deref().filter(|u| !is_hls_url(u)),
        data.location.as_deref().filter(|u| !is_hls_url(u)),
    ];
    for url in progressive_candidates.into_iter().flatten() {
        if !url.is_empty() && !is_preview_url(url) {
            return Some(url.to_string());
        }
    }
    if let Some((_, url)) = collection_progressive.iter().find(|(snipped, u)| !snipped && !is_preview_url(u)) {
        return Some(url.clone());
    }
    // 2. HLS MP3 / AAC (can be assembled cleanly from segments).
    let hls_candidates: Vec<Option<&str>> = vec![
        data.hls_mp3_128_url.as_deref(),
        data.hls_aac_160_url.as_deref(),
        data.hls_aac_96_url.as_deref(),
        data.hls_opus_64_url.as_deref(),
        data.url.as_deref(),
        data.location.as_deref(),
    ];
    for url in hls_candidates.into_iter().flatten() {
        if !url.is_empty() && !is_preview_url(url) {
            return Some(url.to_string());
        }
    }
    if let Some((_, url)) = collection_hls
        .iter()
        .find(|(snipped, u)| !snipped && !is_preview_url(u))
    {
        return Some(url.clone());
    }
    // 3. Only a preview: returned so the caller can tell the track has no full stream here (it
    //    skips any preview URL). A snipped entry whose URL doesn't say so is dropped instead, so
    //    it can never be mistaken for the full track.
    data.preview_mp3_128_url.clone().or_else(|| {
        collection_progressive
            .into_iter()
            .chain(collection_hls)
            .find(|(snipped, url)| *snipped && is_preview_url(url))
            .map(|(_, url)| url)
    })
}

/// A GET for `url`, carrying the OAuth token when it goes to SoundCloud's API: the full stream's
/// HLS playlist is served from `api.soundcloud.com` and answers 401 without it. The CDN segments
/// are signed URLs and never get the token.
fn soundcloud_get(url: &str, access_token: &str) -> HttpRequest {
    let request = HttpRequest::get(url).timeout(API_TIMEOUT);
    if is_soundcloud_api_url(url) {
        request.header("Authorization", format!("OAuth {access_token}"))
    } else {
        request
    }
}

fn download_hls_to_temp(track_key: &str, m3u8_url: &str, access_token: &str) -> Result<PathBuf> {
    let base = Url::parse(m3u8_url)
        .map_err(|error| CoreError::Other(format!("Invalid SoundCloud HLS URL: {error}")))?;
    let resp = http_client::send(&soundcloud_get(m3u8_url, access_token))?;
    if !(200..300).contains(&resp.status) {
        return Err(CoreError::Other(format!(
            "SoundCloud HLS playlist failed with HTTP {}",
            resp.status
        )));
    }
    let playlist_text = resp.text();
    let mut parts: Vec<(String, Option<String>)> = Vec::new();
    let mut pending_byterange: Option<String> = None;

    for raw_line in playlist_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            if let Some(uri) = extract_quoted_attr(rest, "URI") {
                if let Ok(resolved) = base.join(&uri) {
                    parts.push((resolved.to_string(), None));
                }
            }
            continue;
        }
        if let Some(range) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            pending_byterange = parse_byterange(range.trim());
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if let Ok(resolved) = base.join(line) {
            parts.push((resolved.to_string(), pending_byterange.take()));
        }
    }

    if parts.is_empty() {
        return Err(CoreError::Other(
            "SoundCloud HLS playlist contained no audio segments.".into(),
        ));
    }

    let ext = if parts
        .iter()
        .any(|(u, _)| u.contains(".mp4") || u.contains(".m4a") || u.contains(".m4s"))
    {
        "m4a"
    } else if parts.iter().any(|(u, _)| u.contains(".ogg") || u.contains(".opus")) {
        "ogg"
    } else {
        "mp3"
    };
    let dir = stream_cache_dir();
    fs::create_dir_all(&dir)?;
    let safe_key = stream_cache_key(track_key);
    let out_path = dir.join(format!("{safe_key}.{FULL_STREAM_TAG}.{ext}"));
    let tmp_path = dir.join(format!("{safe_key}.{}.tmp", std::process::id()));

    let write_res = (|| -> Result<()> {
        let segments = fetch_segments(&parts, access_token)?;
        let mut out = fs::File::create(&tmp_path)?;
        for segment in &segments {
            out.write_all(segment)?;
        }
        out.flush()?;
        fs::rename(&tmp_path, &out_path)?;
        Ok(())
    })();
    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res?;
    Ok(out_path)
}

/// How many HLS segments download at once: a track is about 60 of them, and one at a time made
/// a four-minute track wait ten seconds before playing.
const SEGMENT_DOWNLOADS: usize = 8;

/// Marks a cached file as a whole track; older builds left 30-second previews in the same folder.
const FULL_STREAM_TAG: &str = "full";

fn stream_cache_dir() -> PathBuf {
    std::env::temp_dir().join("playhead-sc-streams")
}

fn stream_cache_key(track_key: &str) -> String {
    track_key
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// A full download of this track left by an earlier play, if it is still there.
fn cached_full_stream(track_key: &str) -> Option<PathBuf> {
    let key = stream_cache_key(track_key);
    ["mp3", "m4a", "ogg"]
        .iter()
        .map(|ext| stream_cache_dir().join(format!("{key}.{FULL_STREAM_TAG}.{ext}")))
        .find(|path| fs::metadata(path).is_ok_and(|meta| meta.len() > 0))
}

/// Downloads the segments `SEGMENT_DOWNLOADS` at a time, returned in playlist order.
fn fetch_segments(parts: &[(String, Option<String>)], access_token: &str) -> Result<Vec<Vec<u8>>> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Result<Vec<u8>>>>> =
        Mutex::new((0..parts.len()).map(|_| None).collect());
    std::thread::scope(|scope| {
        for _ in 0..SEGMENT_DOWNLOADS.min(parts.len()) {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some((url, range)) = parts.get(index) else {
                    break;
                };
                let mut request = soundcloud_get(url, access_token);
                if let Some(range) = range {
                    request = request.header("Range", range);
                }
                let result = http_client::send(&request).and_then(|segment| {
                    if (200..300).contains(&segment.status) {
                        Ok(segment.body)
                    } else {
                        Err(CoreError::Other(format!(
                            "SoundCloud audio segment failed with HTTP {}",
                            segment.status
                        )))
                    }
                });
                let failed = result.is_err();
                results.lock().expect("segment results")[index] = Some(result);
                if failed {
                    // Stop handing out work; the first failure is reported below.
                    next.store(parts.len(), Ordering::Relaxed);
                    break;
                }
            });
        }
    });
    results
        .into_inner()
        .expect("segment results")
        .into_iter()
        .map(|result| {
            result.unwrap_or_else(|| {
                Err(CoreError::Other("A SoundCloud audio segment was not downloaded.".into()))
            })
        })
        .collect()
}

fn extract_quoted_attr(attrs: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=\"");
    let start = attrs.find(&needle)? + needle.len();
    let end = attrs[start..].find('"')?;
    Some(attrs[start..start + end].to_string())
}

fn parse_byterange(spec: &str) -> Option<String> {
    let mut split = spec.split('@');
    let len: u64 = split.next()?.parse().ok()?;
    let offset: u64 = split.next()?.parse().ok()?;
    if len == 0 {
        return None;
    }
    Some(format!("bytes={offset}-{}", offset + len - 1))
}

fn append_track_authorization(endpoint: &str, track_authorization: Option<&str>) -> String {
    let Some(auth) = track_authorization.filter(|s| !s.is_empty()) else {
        return endpoint.to_string();
    };
    let Ok(mut url) = Url::parse(endpoint) else {
        return endpoint.to_string();
    };
    let already_has = url.query_pairs().any(|(k, _)| k == "track_authorization");
    if !already_has {
        url.query_pairs_mut()
            .append_pair("track_authorization", auth);
    }
    url.to_string()
}

fn is_soundcloud_api_url(url: &str) -> bool {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .is_some_and(|h| h == "api.soundcloud.com" || h == "api-v2.soundcloud.com")
}

fn is_hls_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains(".m3u8") || lower.contains("/hls")
}

fn is_preview_url(url: &str) -> bool {
    url.to_ascii_lowercase().contains("preview")
}

fn percent_encode_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Computes `BASE64URL-NO-PAD(SHA-256(verifier))` for OAuth 2.0 PKCE S256.
pub fn create_code_challenge(verifier: &str) -> String {
    let digest = sha256(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

fn random_base64url(num_bytes: usize) -> Result<String> {
    let mut buf = vec![0u8; num_bytes];
    fill_random_bytes(&mut buf)?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&buf))
}

#[cfg(unix)]
fn fill_random_bytes(buf: &mut [u8]) -> Result<()> {
    use std::io::Read;
    let mut f = fs::File::open("/dev/urandom")?;
    f.read_exact(buf)?;
    Ok(())
}

#[cfg(not(unix))]
fn fill_random_bytes(buf: &mut [u8]) -> Result<()> {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut offset = 0;
    while offset < buf.len() {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(now_ms());
        h.write_usize(offset);
        let bytes = h.finish().to_ne_bytes();
        let take = (buf.len() - offset).min(bytes.len());
        buf[offset..offset + take].copy_from_slice(&bytes[..take]);
        offset += take;
    }
    Ok(())
}

/// Pure-Rust FIPS 180-4 SHA-256 implementation (zero extra crate dependencies).
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for block in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, chunk) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*chunk);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_s256_matches_rfc7636_test_vector() {
        // RFC 7636 Appendix B test vector
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let expected = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert_eq!(create_code_challenge(verifier), expected);
    }

    fn transcoding(url: &str, protocol: &str, snipped: bool) -> SoundCloudTranscoding {
        SoundCloudTranscoding {
            url: url.into(),
            protocol: Some(protocol.into()),
            snipped,
            ..Default::default()
        }
    }

    #[test]
    fn only_soundcloud_api_requests_carry_the_token() {
        let has_token = |url: &str| {
            soundcloud_get(url, "secret")
                .headers
                .iter()
                .any(|(name, value)| name == "Authorization" && value == "OAuth secret")
        };
        assert!(has_token(
            "https://api.soundcloud.com/tracks/soundcloud:tracks:1/streams/abc/hls"
        ));
        assert!(!has_token(
            "https://cf-hls-media.sndcdn.com/media/0/1/abc.128.mp3?Policy=x"
        ));
    }

    #[test]
    fn stream_candidates_leave_out_snipped_previews() {
        let transcodings = [
            transcoding(
                "https://api-v2.soundcloud.com/media/t/a/preview/hls",
                "hls",
                true,
            ),
            transcoding(
                "https://api-v2.soundcloud.com/media/t/b/preview/progressive",
                "progressive",
                true,
            ),
            transcoding(
                "https://api-v2.soundcloud.com/media/t/c/stream/hls",
                "hls",
                false,
            ),
        ];
        let candidates = stream_candidates("soundcloud:tracks:1", None, &transcodings);
        assert_eq!(
            candidates,
            vec![
                format!("{API_ROOT}/tracks/soundcloud%3Atracks%3A1/streams"),
                "https://api-v2.soundcloud.com/media/t/c/stream/hls".to_string(),
            ]
        );
    }

    #[test]
    fn a_full_hls_stream_beats_a_preview_mp3() {
        let data: StreamResponse = serde_json::from_str(
            r#"{
                "http_mp3_128_url": "https://cf-preview-media.sndcdn.com/abc.128.mp3",
                "preview_mp3_128_url": "https://cf-preview-media.sndcdn.com/abc.128.mp3",
                "hls_aac_160_url": "https://cf-hls-media.sndcdn.com/playlist/abc.aac/playlist.m3u8"
            }"#,
        )
        .unwrap();
        assert_eq!(
            choose_progressive_first(&data).as_deref(),
            Some("https://cf-hls-media.sndcdn.com/playlist/abc.aac/playlist.m3u8")
        );
    }

    #[test]
    fn a_preview_only_response_is_marked_as_one() {
        let data: StreamResponse = serde_json::from_str(
            r#"{
                "collection": [
                    {"url": "https://api-v2.soundcloud.com/media/t/a/preview/hls",
                     "snipped": true, "format": {"protocol": "hls"}}
                ]
            }"#,
        )
        .unwrap();
        let chosen = choose_progressive_first(&data).unwrap();
        assert!(is_preview_url(&chosen));
    }

    #[test]
    fn parses_callback_url_query_and_bare_code() {
        let (code, state) =
            parse_callback_input("playhead://soundcloud/callback?code=abc123&state=xyz789")
                .unwrap();
        assert_eq!(code, "abc123");
        assert_eq!(state.as_deref(), Some("xyz789"));

        let (code2, state2) = parse_callback_input("code=only_code&state=s2").unwrap();
        assert_eq!(code2, "only_code");
        assert_eq!(state2.as_deref(), Some("s2"));

        let (code3, state3) = parse_callback_input("bare_code_token").unwrap();
        assert_eq!(code3, "bare_code_token");
        assert_eq!(state3, None);

        let err = parse_callback_input(
            "playhead://soundcloud/callback?error=access_denied&error_description=Cancelled",
        )
        .unwrap_err();
        assert!(err.to_string().contains("Cancelled"));
    }

    #[test]
    fn upgrades_artwork_url_to_t500x500() {
        assert_eq!(
            upgrade_artwork_url(Some(
                "https://i1.sndcdn.com/artworks-0001-large.jpg".into()
            ))
            .as_deref(),
            Some("https://i1.sndcdn.com/artworks-0001-t500x500.jpg")
        );
    }

    #[test]
    fn prefers_progressive_mp3_over_hls_for_symphonia() {
        let resp = StreamResponse {
            http_mp3_128_url: Some("https://cf-media.sndcdn.com/prog.mp3".into()),
            hls_aac_160_url: Some("https://cf-hls-media.sndcdn.com/playlist.m3u8".into()),
            hls_mp3_128_url: None,
            hls_aac_96_url: None,
            hls_opus_64_url: None,
            preview_mp3_128_url: None,
            url: None,
            location: None,
            collection: None,
        };
        assert_eq!(
            choose_progressive_first(&resp).as_deref(),
            Some("https://cf-media.sndcdn.com/prog.mp3")
        );
    }
}
