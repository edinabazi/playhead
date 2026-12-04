//! Jellyfin / Emby REST API client.
//!
//! Authenticates via API key or username + password (`/Users/AuthenticateByName`), paginates
//! `Audio` items recursively, and builds direct `/Audio/{id}/stream?static=true` playback URLs.

use std::time::Duration;

use playhead_core::http_client::{self, HttpRequest};
use serde_json::{json, Value};

use crate::ids::make_id;
use crate::records::{LibraryArtwork, LibraryTrack};

const PAGE_LIMIT: usize = 500;
const AUTH_HEADER_BASE: &str =
    r#"MediaBrowser Client="Playhead", Device="Desktop", DeviceId="playhead-desktop", Version="1.0""#;

#[derive(Clone, Debug)]
pub struct JellyfinClient {
    base_url: String,
    username: String,
    /// Either a password (with non-empty username) or an API key (when username is empty).
    secret: String,
}

#[derive(Clone, Debug)]
struct Session {
    token: String,
    user_id: String,
}

impl JellyfinClient {
    pub fn new(base_url: &str, username: &str, secret: &str) -> Self {
        Self {
            base_url: base_url.trim().trim_end_matches('/').to_string(),
            username: username.trim().to_string(),
            secret: secret.to_string(),
        }
    }

    pub fn test_connection(&self) -> Result<String, String> {
        let info_url = format!("{}/System/Info/Public", self.base_url);
        let resp = http_client::send(&HttpRequest::get(info_url).timeout(Duration::from_secs(10)))
            .map_err(|e| e.to_string())?;
        if resp.status >= 400 {
            return Err(format!("Jellyfin server returned HTTP {}", resp.status));
        }
        let info: Value = serde_json::from_slice(&resp.body).unwrap_or_default();
        let name = info
            .get("ServerName")
            .and_then(Value::as_str)
            .unwrap_or("Jellyfin");
        let version = info
            .get("Version")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        // Verify credentials too so bad logins are caught immediately.
        let _ = self.authenticate()?;
        Ok(format!("Connected to {name} ({version})."))
    }

    /// Fetches all audio tracks accessible to the user.
    pub fn fetch_tracks(&self, folder_id: &str) -> Result<Vec<LibraryTrack>, String> {
        let session = self.authenticate()?;
        let mut tracks = Vec::new();
        let mut start_index = 0usize;
        loop {
            let url = format!(
                "{}/Users/{}/Items?IncludeItemTypes=Audio&Recursive=true&StartIndex={start_index}&Limit={PAGE_LIMIT}&Fields=MediaSources,Genres",
                self.base_url, session.user_id
            );
            let req = HttpRequest::get(url)
                .header("X-Emby-Token", session.token.clone())
                .header("X-Emby-Authorization", AUTH_HEADER_BASE)
                .timeout(Duration::from_secs(20));
            let resp = http_client::send(&req).map_err(|e| e.to_string())?;
            if resp.status >= 400 {
                return Err(format!("Jellyfin item query failed (HTTP {})", resp.status));
            }
            let parsed: Value = serde_json::from_slice(&resp.body)
                .map_err(|e| format!("Invalid Jellyfin JSON: {e}"))?;
            let items = parsed
                .get("Items")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if items.is_empty() {
                break;
            }
            let batch_len = items.len();
            for item in &items {
                if let Some(track) = self.item_to_track(item, &session.token, folder_id) {
                    tracks.push(track);
                }
            }
            let total = parsed
                .get("TotalRecordCount")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            start_index += batch_len;
            if batch_len < PAGE_LIMIT || (total > 0 && start_index >= total) {
                break;
            }
        }
        Ok(tracks)
    }

    fn authenticate(&self) -> Result<Session, String> {
        if !self.username.is_empty() {
            let url = format!("{}/Users/AuthenticateByName", self.base_url);
            let payload = json!({
                "Username": self.username,
                "Pw": self.secret,
            })
            .to_string()
            .into_bytes();
            let req = HttpRequest::post(url, payload)
                .header("Content-Type", "application/json")
                .header("X-Emby-Authorization", AUTH_HEADER_BASE)
                .timeout(Duration::from_secs(10));
            let resp = http_client::send(&req).map_err(|e| e.to_string())?;
            if resp.status == 401 || resp.status == 403 {
                return Err("Jellyfin authentication failed.".into());
            }
            if resp.status >= 400 {
                return Err(format!("Jellyfin auth returned HTTP {}", resp.status));
            }
            let data: Value = serde_json::from_slice(&resp.body)
                .map_err(|e| format!("Invalid auth JSON: {e}"))?;
            let token = data
                .get("AccessToken")
                .and_then(Value::as_str)
                .ok_or_else(|| "Missing AccessToken in Jellyfin auth response".to_string())?
                .to_string();
            let user_id = data
                .get("User")
                .and_then(|u| u.get("Id"))
                .and_then(Value::as_str)
                .ok_or_else(|| "Missing User.Id in Jellyfin auth response".to_string())?
                .to_string();
            return Ok(Session { token, user_id });
        }

        // API key mode: query /Users to locate the first user id.
        let url = format!("{}/Users", self.base_url);
        let req = HttpRequest::get(url)
            .header("X-Emby-Token", self.secret.clone())
            .timeout(Duration::from_secs(10));
        let resp = http_client::send(&req).map_err(|e| e.to_string())?;
        if resp.status >= 400 {
            return Err(format!("Jellyfin API key rejected (HTTP {})", resp.status));
        }
        let users: Value = serde_json::from_slice(&resp.body)
            .map_err(|e| format!("Invalid /Users JSON: {e}"))?;
        let user_id = users
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|u| u.get("Id"))
            .and_then(Value::as_str)
            .ok_or_else(|| "No Jellyfin users found for API key".to_string())?
            .to_string();
        Ok(Session {
            token: self.secret.clone(),
            user_id,
        })
    }

    fn item_to_track(&self, item: &Value, token: &str, folder_id: &str) -> Option<LibraryTrack> {
        let item_id = item.get("Id")?.as_str()?;
        let title = item
            .get("Name")
            .and_then(Value::as_str)
            .unwrap_or("Untitled")
            .to_string();
        let artist = item
            .get("Artists")
            .and_then(Value::as_array)
            .and_then(|arr| {
                let joined: Vec<&str> = arr.iter().filter_map(Value::as_str).collect();
                (!joined.is_empty()).then(|| joined.join(", "))
            })
            .or_else(|| {
                item.get("AlbumArtist")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "Unknown Artist".into());
        let album = item
            .get("Album")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let album_artist = item
            .get("AlbumArtist")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let genre = item
            .get("Genres")
            .and_then(Value::as_array)
            .and_then(|arr| {
                let joined: Vec<&str> = arr.iter().filter_map(Value::as_str).collect();
                (!joined.is_empty()).then(|| joined.join(", "))
            });
        // Jellyfin stores durations in 100-nanosecond ticks.
        let duration = item
            .get("RunTimeTicks")
            .and_then(Value::as_f64)
            .map(|ticks| ticks / 10_000_000.0)
            .unwrap_or(0.0);
        let year = item.get("ProductionYear").and_then(Value::as_f64);
        let track_number = item.get("IndexNumber").and_then(Value::as_f64);
        let disk_number = item.get("ParentIndexNumber").and_then(Value::as_f64);
        let media_source = item
            .get("MediaSources")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first());
        let container = media_source
            .and_then(|m| m.get("Container"))
            .and_then(Value::as_str)
            .unwrap_or("mp3");
        let bit_rate = media_source
            .and_then(|m| m.get("Bitrate"))
            .and_then(Value::as_f64);
        let file_size = media_source
            .and_then(|m| m.get("Size"))
            .and_then(Value::as_f64);
        let stream_url = format!(
            "{}/Audio/{item_id}/stream.{container}?static=true&api_key={token}",
            self.base_url
        );
        let has_image = item
            .get("ImageTags")
            .and_then(|t| t.get("Primary"))
            .is_some();
        let artwork = has_image.then(|| LibraryArtwork {
            mime_type: "image/jpeg".into(),
            src: Some(format!(
                "{}/Items/{item_id}/Images/Primary?maxWidth=512&api_key={token}",
                self.base_url
            )),
            ..Default::default()
        });

        Some(LibraryTrack {
            id: make_id(&format!("jellyfin:{}:{item_id}", self.base_url)),
            path: stream_url,
            file_name: format!("{title}.{container}"),
            file_size,
            folder_id: folder_id.to_string(),
            title,
            artist,
            album,
            album_artist,
            genre,
            year,
            track_number,
            disk_number,
            duration,
            audio_format: Some(container.to_ascii_uppercase()),
            bit_rate,
            artwork,
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn authenticates_and_syncs_tracks_from_mock_jellyfin() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            for _ in 0..4 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                let first = req.lines().next().unwrap_or("");
                let body = if first.contains("/System/Info/Public") {
                    r#"{"ServerName":"Home NAS","Version":"10.10.0"}"#
                } else if first.contains("/Users/AuthenticateByName") {
                    r#"{"AccessToken":"tok-999","User":{"Id":"u-1"}}"#
                } else {
                    assert!(req.contains("X-Emby-Token: tok-999"));
                    r#"{"TotalRecordCount":1,"Items":[{"Id":"item-42","Name":"Archangel","Artists":["Burial"],"Album":"Untrue","Genres":["Dubstep"],"ProductionYear":2007,"IndexNumber":2,"RunTimeTicks":2390000000,"MediaSources":[{"Container":"flac","Bitrate":950000,"Size":28000000}]}]}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
        });

        let client = JellyfinClient::new(&format!("http://{addr}"), "edin", "pass");
        let status = client.test_connection().unwrap();
        assert!(status.contains("Home NAS"));

        let tracks = client.fetch_tracks("net:jf1").unwrap();
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].title, "Archangel");
        assert_eq!(tracks[0].artist, "Burial");
        assert_eq!(tracks[0].album.as_deref(), Some("Untrue"));
        assert!((tracks[0].duration - 239.0).abs() < 0.01);
        assert!(tracks[0].path.contains("/Audio/item-42/stream.flac"));
        handle.join().unwrap();
    }
}
