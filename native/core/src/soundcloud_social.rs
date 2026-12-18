//! SoundCloud social, search, waveform, BPM, and playlist-editing APIs.
//!
//! Included as a submodule of `crate::soundcloud` so the main module stays focused on auth,
//! collections, and stream resolution while all public items remain under `playhead_core::soundcloud`.

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;

use super::{
    api_get_json, get_playlist_tracks, map_api_track, percent_encode_segment, playlist_resource_id,
    refresh_session, ApiPlaylist, ApiTrack, ResolvedStream, SoundCloudCollection,
    SoundCloudCollectionKind, SoundCloudTrackRecord, API_ROOT, API_TIMEOUT,
};
use crate::analysis::{self, AnalysisOptions};
use crate::error::{CoreError, Result};
use crate::http_client::{self, HttpRequest};

const MAX_COMMENT_PAGES: usize = 5;
const MAX_BPM_ANALYSIS_BYTES: usize = 25 * 1024 * 1024;
const MAX_BPM_ANALYSIS_DURATION_SECS: f64 = 15.0 * 60.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundCloudComment {
    pub id: String,
    pub body: String,
    /// Position in the track in seconds.
    pub time: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_url: Option<String>,
}

/// An edit to one of the user's SoundCloud playlists (matching `SoundCloudPlaylistEdit` in 0.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SoundCloudPlaylistEdit {
    Add {
        track_ids: Vec<u64>,
    },
    Remove {
        track_ids: Vec<u64>,
    },
    Move {
        track_ids: Vec<u64>,
        target_track_id: u64,
        after: bool,
    },
}

/// Pure track-ID list transformation matching `src/shared/soundcloud-playlist.ts`.
pub fn apply_playlist_edit(current: &[u64], edit: &SoundCloudPlaylistEdit) -> Vec<u64> {
    match edit {
        SoundCloudPlaylistEdit::Add { track_ids } => {
            let mut out = current.to_vec();
            let mut seen: HashSet<u64> = current.iter().copied().collect();
            for &id in track_ids {
                if seen.insert(id) {
                    out.push(id);
                }
            }
            out
        }
        SoundCloudPlaylistEdit::Remove { track_ids } => {
            let drop_set: HashSet<u64> = track_ids.iter().copied().collect();
            current
                .iter()
                .copied()
                .filter(|id| !drop_set.contains(id))
                .collect()
        }
        SoundCloudPlaylistEdit::Move {
            track_ids,
            target_track_id,
            after,
        } => {
            let move_set: HashSet<u64> = track_ids.iter().copied().collect();
            if move_set.contains(target_track_id) {
                return current.to_vec();
            }
            let moving: Vec<u64> = current
                .iter()
                .copied()
                .filter(|id| move_set.contains(id))
                .collect();
            if moving.is_empty() {
                return current.to_vec();
            }
            let rest: Vec<u64> = current
                .iter()
                .copied()
                .filter(|id| !move_set.contains(id))
                .collect();
            let Some(target_idx) = rest.iter().position(|id| id == target_track_id) else {
                return current.to_vec();
            };
            let insert_at = if *after { target_idx + 1 } else { target_idx };
            let mut out = Vec::with_capacity(current.len());
            out.extend_from_slice(&rest[..insert_at]);
            out.extend_from_slice(&moving);
            out.extend_from_slice(&rest[insert_at..]);
            out
        }
    }
}

#[derive(Deserialize)]
struct ApiCommentUser {
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    avatar_url: Option<String>,
    #[serde(default)]
    permalink_url: Option<String>,
}

#[derive(Deserialize)]
struct ApiComment {
    #[serde(default)]
    id: Option<Value>,
    #[serde(default)]
    urn: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    timestamp: Option<f64>,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    user: Option<ApiCommentUser>,
}

#[derive(Deserialize)]
struct ApiWaveform {
    #[serde(default)]
    samples: Vec<f64>,
}

fn api_write_json<T: serde::de::DeserializeOwned>(
    state_path: &Path,
    method: &str,
    path: &str,
    body: Option<&Value>,
    forbidden_message: &str,
) -> Result<Option<T>> {
    let url = format!("{API_ROOT}{path}");
    let body_bytes = match body {
        Some(v) => Some(
            serde_json::to_vec(v)
                .map_err(|e| CoreError::Other(format!("Failed to serialize SoundCloud body: {e}")))?,
        ),
        None => None,
    };
    let mut token = refresh_session(state_path, false)?;
    for attempt in 0..2 {
        let mut req = HttpRequest::new(method, &url)
            .header("Accept", "application/json; charset=utf-8")
            .header("Authorization", format!("OAuth {token}"))
            .timeout(API_TIMEOUT);
        if let Some(ref bytes) = body_bytes {
            req = req.header("Content-Type", "application/json");
            req.body = Some(bytes.clone());
        }
        let resp = http_client::send(&req)?;
        if resp.status == 401 && attempt == 0 {
            token = refresh_session(state_path, true)?;
            continue;
        }
        if (200..300).contains(&resp.status) {
            if resp.body.is_empty() {
                return Ok(None);
            }
            return Ok(serde_json::from_slice(&resp.body).ok());
        }
        if resp.status == 401 || resp.status == 403 {
            return Err(CoreError::Other(forbidden_message.to_string()));
        }
        let message = serde_json::from_slice::<Value>(&resp.body)
            .ok()
            .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(str::to_string))
            .unwrap_or_else(|| format!("SoundCloud request failed ({}).", resp.status));
        return Err(CoreError::Other(message));
    }
    Err(CoreError::Other(forbidden_message.to_string()))
}

fn track_resource(track_id: u64, track_urn: Option<&str>) -> String {
    track_urn
        .filter(|s| !s.is_empty())
        .map(percent_encode_segment)
        .unwrap_or_else(|| track_id.to_string())
}

fn playlist_id_from_collection(collection_id: &str) -> Result<&str> {
    collection_id
        .strip_prefix("playlist:")
        .filter(|id| !id.is_empty())
        .ok_or_else(|| CoreError::Other("Only playlists can be edited.".into()))
}

/// Likes or unlikes a track on SoundCloud.
pub fn set_track_liked(
    state_path: &Path,
    track_id: u64,
    track_urn: Option<&str>,
    liked: bool,
) -> Result<()> {
    let method = if liked { "POST" } else { "DELETE" };
    let resource = track_resource(track_id, track_urn);
    api_write_json::<Value>(
        state_path,
        method,
        &format!("/likes/tracks/{resource}"),
        None,
        "SoundCloud did not allow updating this like.",
    )?;
    Ok(())
}

/// Searches SoundCloud tracks (`GET /tracks?q=...`), matching Electron's 20-result query.
pub fn search_tracks(state_path: &Path, query: &str) -> Result<Vec<SoundCloudTrackRecord>> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let encoded_q = percent_encode_segment(trimmed);
    let path = format!(
        "/tracks?q={encoded_q}&limit=20&linked_partitioning=1&access=playable,preview"
    );
    let value: Value = api_get_json(state_path, &path)?;
    Ok(extract_tracks_from_page(&value))
}

/// Fetches up to 20 playable related tracks for a SoundCloud track (radio / station).
pub fn get_related_tracks(
    state_path: &Path,
    track_id: u64,
    track_urn: Option<&str>,
) -> Result<Vec<SoundCloudTrackRecord>> {
    let resource = track_resource(track_id, track_urn);
    let path = format!(
        "/tracks/{resource}/related?limit=20&linked_partitioning=1&access=playable"
    );
    let value: Value = api_get_json(state_path, &path)?;
    Ok(extract_tracks_from_page(&value))
}

fn extract_tracks_from_page(value: &Value) -> Vec<SoundCloudTrackRecord> {
    let list = value
        .as_array()
        .or_else(|| value.get("collection").and_then(|v| v.as_array()));
    let Some(entries) = list else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| serde_json::from_value::<ApiTrack>(entry.clone()).ok())
        .filter_map(map_api_track)
        .collect()
}

fn small_avatar_url(raw: Option<&str>) -> Option<String> {
    let url = raw?.trim();
    if url.is_empty() {
        return None;
    }
    if let Some(pos) = url.rfind("-large.") {
        let mut out = String::with_capacity(url.len());
        out.push_str(&url[..pos]);
        out.push_str("-small.");
        out.push_str(&url[pos + "-large.".len()..]);
        return Some(out);
    }
    Some(url.to_string())
}

fn map_api_comment(raw: ApiComment) -> Option<SoundCloudComment> {
    let timestamp = raw.timestamp?;
    let body = raw.body.filter(|b| !b.is_empty())?;
    let id = raw
        .urn
        .filter(|s| !s.is_empty())
        .or_else(|| {
            raw.id.map(|v| match v {
                Value::String(s) => s,
                other => other.to_string(),
            })
        })
        .unwrap_or_default();
    let user = raw.user;
    let username = user
        .as_ref()
        .and_then(|u| u.username.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "SoundCloud user".into());
    let avatar_url = user
        .as_ref()
        .and_then(|u| small_avatar_url(u.avatar_url.as_deref()));
    let user_url = user.and_then(|u| u.permalink_url);
    Some(SoundCloudComment {
        id,
        body,
        time: (timestamp / 1000.0).max(0.0),
        created_at: raw.created_at,
        username,
        avatar_url,
        user_url,
    })
}

/// Fetches timed comments for a SoundCloud track (up to 5 pages), sorted by timestamp.
pub fn get_comments(
    state_path: &Path,
    track_id: u64,
    track_urn: Option<&str>,
) -> Result<Vec<SoundCloudComment>> {
    let resource = track_resource(track_id, track_urn);
    let mut next_url = Some(format!(
        "{API_ROOT}/tracks/{resource}/comments?linked_partitioning=1&limit=200"
    ));
    let mut comments = Vec::new();
    for _ in 0..MAX_COMMENT_PAGES {
        let Some(url) = next_url.take() else { break };
        let value: Value = api_get_json(state_path, &url)?;
        if let Some(arr) = value.as_array() {
            for entry in arr {
                if let Ok(item) = serde_json::from_value::<ApiComment>(entry.clone()) {
                    if let Some(c) = map_api_comment(item) {
                        comments.push(c);
                    }
                }
            }
            break;
        }
        if let Some(arr) = value.get("collection").and_then(|v| v.as_array()) {
            for entry in arr {
                if let Ok(item) = serde_json::from_value::<ApiComment>(entry.clone()) {
                    if let Some(c) = map_api_comment(item) {
                        comments.push(c);
                    }
                }
            }
        }
        next_url = value
            .get("next_href")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    comments.sort_by(|a, b| a.time.total_cmp(&b.time));
    Ok(comments)
}

/// Posts a new comment pinned at `time_secs` on a SoundCloud track.
pub fn post_comment(
    state_path: &Path,
    track_id: u64,
    track_urn: Option<&str>,
    body: &str,
    time_secs: f64,
) -> Result<SoundCloudComment> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(CoreError::Other("Comment cannot be empty.".into()));
    }
    let resource = track_resource(track_id, track_urn);
    let timestamp_ms = (time_secs.max(0.0) * 1000.0).round() as u64;
    let payload = json!({
        "comment": {
            "body": trimmed,
            "timestamp": timestamp_ms,
        }
    });
    let created: Option<ApiComment> = api_write_json(
        state_path,
        "POST",
        &format!("/tracks/{resource}/comments"),
        Some(&payload),
        "SoundCloud did not allow commenting on this track.",
    )?;
    created
        .and_then(map_api_comment)
        .ok_or_else(|| CoreError::Other("SoundCloud did not return the new comment.".into()))
}

/// Creates a private playlist on SoundCloud with optional initial track IDs.
pub fn create_playlist(
    state_path: &Path,
    title: &str,
    track_ids: &[u64],
) -> Result<SoundCloudCollection> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return Err(CoreError::Other("Playlist name cannot be empty.".into()));
    }
    let mut seen = HashSet::new();
    let tracks: Vec<Value> = track_ids
        .iter()
        .copied()
        .filter(|id| seen.insert(*id))
        .map(|id| json!({ "id": id }))
        .collect();
    let payload = json!({
        "playlist": {
            "title": trimmed,
            "sharing": "private",
            "tracks": tracks,
        }
    });
    let created: ApiPlaylist = api_write_json(
        state_path,
        "POST",
        "/playlists",
        Some(&payload),
        "SoundCloud did not allow creating a playlist.",
    )?
    .ok_or_else(|| CoreError::Other("SoundCloud did not return the new playlist.".into()))?;
    let resource_id = playlist_resource_id(&created)
        .ok_or_else(|| CoreError::Other("SoundCloud returned a playlist without an ID.".into()))?;
    let count = created
        .track_count
        .or_else(|| created.tracks.as_ref().map(|t| t.len() as u64))
        .unwrap_or(tracks.len() as u64);
    Ok(SoundCloudCollection {
        id: format!("playlist:{resource_id}"),
        title: created
            .title
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| trimmed.to_string()),
        subtitle: created.user.and_then(|u| u.username),
        track_count: Some(count),
        kind: SoundCloudCollectionKind::Tracks,
    })
}

/// Renames a SoundCloud playlist owned by the signed-in user.
pub fn rename_playlist(state_path: &Path, collection_id: &str, title: &str) -> Result<()> {
    let playlist_id = playlist_id_from_collection(collection_id)?;
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return Err(CoreError::Other("Playlist name cannot be empty.".into()));
    }
    let payload = json!({ "playlist": { "title": trimmed } });
    api_write_json::<Value>(
        state_path,
        "PUT",
        &format!("/playlists/{}", percent_encode_segment(playlist_id)),
        Some(&payload),
        "SoundCloud only allows renaming playlists you own.",
    )?;
    Ok(())
}

/// Deletes a SoundCloud playlist owned by the signed-in user.
pub fn delete_playlist(state_path: &Path, collection_id: &str) -> Result<()> {
    let playlist_id = playlist_id_from_collection(collection_id)?;
    api_write_json::<Value>(
        state_path,
        "DELETE",
        &format!("/playlists/{}", percent_encode_segment(playlist_id)),
        None,
        "SoundCloud only allows deleting playlists you own.",
    )?;
    Ok(())
}

/// Applies an add/remove/move edit to a SoundCloud playlist and returns `(changed, updated_tracks)`.
pub fn edit_playlist(
    state_path: &Path,
    collection_id: &str,
    edit: &SoundCloudPlaylistEdit,
) -> Result<(usize, Vec<SoundCloudTrackRecord>)> {
    let playlist_id = playlist_id_from_collection(collection_id)?;
    let current = get_playlist_tracks(state_path, playlist_id)?;
    let current_ids: Vec<u64> = current.iter().map(|t| t.id).collect();
    let next_ids = apply_playlist_edit(&current_ids, edit);
    let changed = match edit {
        SoundCloudPlaylistEdit::Move { .. } => usize::from(next_ids != current_ids),
        _ => current_ids.len().abs_diff(next_ids.len()),
    };
    if changed == 0 {
        return Ok((0, current));
    }
    let tracks_payload: Vec<Value> = next_ids.iter().map(|id| json!({ "id": id })).collect();
    let payload = json!({ "playlist": { "tracks": tracks_payload } });
    api_write_json::<Value>(
        state_path,
        "PUT",
        &format!("/playlists/{}", percent_encode_segment(playlist_id)),
        Some(&payload),
        "SoundCloud only allows editing playlists you own.",
    )?;
    let updated = get_playlist_tracks(state_path, playlist_id)?;
    Ok((changed, updated))
}

/// Converts a SoundCloud waveform `.png` URL on `*.sndcdn.com` into its `.json` peaks URL.
pub fn create_waveform_json_url(raw: &str) -> Option<String> {
    let mut parsed = Url::parse(raw).ok()?;
    if parsed.scheme() != "https" && parsed.scheme() != "http" {
        return None;
    }
    let host = parsed.host_str()?;
    if host != "sndcdn.com" && !host.ends_with(".sndcdn.com") {
        return None;
    }
    let path = parsed.path().to_string();
    if let Some(stem) = path.strip_suffix(".png") {
        parsed.set_path(&format!("{stem}.json"));
    } else if !path.ends_with(".json") {
        return None;
    }
    Some(parsed.to_string())
}

/// Maps raw SoundCloud waveform sample heights onto `0.0..=1.0` with 0.4's percentile contrast curve.
pub fn map_waveform_peaks(samples: &[f64]) -> Option<Vec<f64>> {
    if samples.is_empty() {
        return None;
    }
    let mut positive: Vec<f64> = samples
        .iter()
        .copied()
        .filter(|s| s.is_finite() && *s > 0.0)
        .collect();
    if positive.is_empty() {
        return None;
    }
    positive.sort_by(|a, b| a.total_cmp(b));
    let pct = |p: f64| -> f64 {
        let idx = ((p * positive.len() as f64).floor() as usize).min(positive.len() - 1);
        positive[idx]
    };
    let floor = pct(0.12);
    let ceiling = (floor + 1.0).max(pct(0.98));
    let span = ceiling - floor;
    let peaks = samples
        .iter()
        .map(|&s| {
            let v = if s.is_finite() { s } else { 0.0 };
            let norm = ((v - floor) / span).clamp(0.0, 1.0);
            norm.powf(1.7)
        })
        .collect();
    Some(peaks)
}

/// Fetches waveform peaks for a SoundCloud track from its `waveform_url` JSON endpoint.
pub fn get_waveform_peaks(
    state_path: &Path,
    track_id: u64,
    waveform_url: Option<&str>,
) -> Option<Vec<f64>> {
    let source = match waveform_url.filter(|s| !s.is_empty()) {
        Some(url) => url.to_string(),
        None => {
            let track: ApiTrack = api_get_json(state_path, &format!("/tracks/{track_id}")).ok()?;
            track.waveform_url?
        }
    };
    let json_url = create_waveform_json_url(&source)?;
    let req = HttpRequest::get(&json_url)
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(10));
    let resp = http_client::send(&req).ok()?;
    if !(200..300).contains(&resp.status) {
        return None;
    }
    let parsed: ApiWaveform = serde_json::from_slice(&resp.body).ok()?;
    map_waveform_peaks(&parsed.samples)
}

/// Analyses BPM for a resolved SoundCloud stream (local HLS file or bounded progressive HTTP download).
pub fn analyze_stream_bpm(
    resolved: &ResolvedStream,
    duration_secs: f64,
    cancel: &AtomicBool,
) -> Option<f64> {
    if duration_secs > MAX_BPM_ANALYSIS_DURATION_SECS {
        return None;
    }
    let options = AnalysisOptions {
        peaks: false,
        fallback_duration: duration_secs.max(0.0),
        bpm: true,
        key: false,
        loudness: false,
    };
    match resolved {
        ResolvedStream::LocalFile(path) => {
            let meta = std::fs::metadata(path).ok()?;
            if meta.len() as usize > MAX_BPM_ANALYSIS_BYTES {
                return None;
            }
            analysis::analyze_file(path, options, cancel)
                .ok()
                .and_then(|r| r.bpm)
                .map(f64::from)
        }
        ResolvedStream::Url { url, headers, .. } => {
            let mut req = HttpRequest::get(url).timeout(Duration::from_secs(20));
            for (k, v) in headers {
                req = req.header(k, v);
            }
            let resp = http_client::send_stream(&req).ok()?;
            if !(200..300).contains(&resp.status) {
                return None;
            }
            if let Some(len) = resp
                .header("content-length")
                .and_then(|v| v.parse::<usize>().ok())
            {
                if len > MAX_BPM_ANALYSIS_BYTES {
                    return None;
                }
            }
            let ext = resp
                .header("content-type")
                .and_then(|ct| {
                    let lower = ct.to_ascii_lowercase();
                    if lower.contains("mpeg") || lower.contains("mp3") {
                        Some("mp3")
                    } else if lower.contains("mp4") || lower.contains("aac") {
                        Some("m4a")
                    } else if lower.contains("ogg") || lower.contains("opus") {
                        Some("ogg")
                    } else {
                        None
                    }
                })
                .or(Some("mp3"));
            let mut bytes = Vec::new();
            resp.reader
                .take((MAX_BPM_ANALYSIS_BYTES + 1) as u64)
                .read_to_end(&mut bytes)
                .ok()?;
            if bytes.is_empty() || bytes.len() > MAX_BPM_ANALYSIS_BYTES {
                return None;
            }
            analysis::analyze_bytes(bytes, ext, options, cancel)
                .ok()
                .and_then(|r| r.bpm)
                .map(f64::from)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waveform_png_url_converts_to_json() {
        assert_eq!(
            create_waveform_json_url("https://w1.sndcdn.com/abc123_m.png").as_deref(),
            Some("https://w1.sndcdn.com/abc123_m.json")
        );
        assert_eq!(
            create_waveform_json_url("https://wave.sndcdn.com/abc123_m.json").as_deref(),
            Some("https://wave.sndcdn.com/abc123_m.json")
        );
        assert!(create_waveform_json_url("https://evil.example/foo.png").is_none());
    }

    #[test]
    fn maps_waveform_peaks_with_percentile_curve() {
        let samples = vec![10.0, 20.0, 40.0, 80.0, 120.0, 140.0, 100.0, 50.0, 10.0, 0.0];
        let peaks = map_waveform_peaks(&samples).unwrap();
        assert_eq!(peaks.len(), samples.len());
        assert!(peaks.iter().all(|&p| (0.0..=1.0).contains(&p)));
        assert!((peaks[5] - 1.0).abs() < 1e-6);
        assert_eq!(peaks[9], 0.0);
    }

    #[test]
    fn playlist_edit_add_remove_move_match_electron() {
        let base = vec![1, 2, 3, 4];
        assert_eq!(
            apply_playlist_edit(
                &base,
                &SoundCloudPlaylistEdit::Add {
                    track_ids: vec![2, 5, 5, 6]
                }
            ),
            vec![1, 2, 3, 4, 5, 6]
        );
        assert_eq!(
            apply_playlist_edit(
                &base,
                &SoundCloudPlaylistEdit::Remove {
                    track_ids: vec![2, 4]
                }
            ),
            vec![1, 3]
        );
        assert_eq!(
            apply_playlist_edit(
                &base,
                &SoundCloudPlaylistEdit::Move {
                    track_ids: vec![4],
                    target_track_id: 2,
                    after: false,
                }
            ),
            vec![1, 4, 2, 3]
        );
        assert_eq!(
            apply_playlist_edit(
                &base,
                &SoundCloudPlaylistEdit::Move {
                    track_ids: vec![1, 3],
                    target_track_id: 2,
                    after: true,
                }
            ),
            vec![2, 1, 3, 4]
        );
    }

    #[test]
    fn small_avatar_replaces_large_suffix() {
        assert_eq!(
            small_avatar_url(Some("https://i1.sndcdn.com/avatars-000-large.jpg")).as_deref(),
            Some("https://i1.sndcdn.com/avatars-000-small.jpg")
        );
    }
}
