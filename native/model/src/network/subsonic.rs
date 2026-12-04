//! OpenSubsonic / Subsonic / Navidrome REST API 1.16.1 client.
//!
//! Uses salted MD5 token authentication (`t = md5(password + salt)`), paginates albums via
//! `getAlbumList2.view`, and maps tracks to Playhead `LibraryTrack` records whose `path` is the
//! authenticated `stream.view` URL.

use std::time::Duration;

use md5::{Digest, Md5};
use playhead_core::http_client::{self, HttpRequest};
use serde_json::Value;
use url::Url;

use crate::ids::make_id;
use crate::records::{LibraryArtwork, LibraryTrack};

const API_VERSION: &str = "1.16.1";
const CLIENT_NAME: &str = "Playhead";
const ALBUM_PAGE_SIZE: usize = 500;

#[derive(Clone, Debug)]
pub struct SubsonicClient {
    base_url: String,
    username: String,
    password: String,
}

impl SubsonicClient {
    pub fn new(base_url: &str, username: &str, password: &str) -> Self {
        Self {
            base_url: base_url.trim().trim_end_matches('/').to_string(),
            username: username.to_string(),
            password: password.to_string(),
        }
    }

    /// Tests connectivity and credentials using `ping.view`.
    pub fn ping(&self) -> Result<String, String> {
        let body = self.call("ping.view", &[])?;
        let version = body
            .get("serverVersion")
            .or_else(|| body.get("version"))
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let kind = body
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("Subsonic");
        Ok(format!("Connected to {kind} ({version})."))
    }

    /// Fetches all tracks from the server by paginating albums via `getAlbumList2` + `getAlbum`.
    pub fn fetch_tracks(&self, folder_id: &str) -> Result<Vec<LibraryTrack>, String> {
        let mut tracks = Vec::new();
        let mut offset = 0usize;
        loop {
            let size_str = ALBUM_PAGE_SIZE.to_string();
            let offset_str = offset.to_string();
            let resp = self.call(
                "getAlbumList2.view",
                &[
                    ("type", "alphabeticalByName"),
                    ("size", &size_str),
                    ("offset", &offset_str),
                ],
            )?;
            let albums = resp
                .get("albumList2")
                .and_then(|v| v.get("album"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if albums.is_empty() {
                break;
            }
            let batch_count = albums.len();
            for album in albums {
                let Some(album_id) = album.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let album_resp = self.call("getAlbum.view", &[("id", album_id)])?;
                let songs = album_resp
                    .get("album")
                    .and_then(|a| a.get("song"))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                for song in songs {
                    if let Some(track) = self.song_to_track(&song, folder_id) {
                        tracks.push(track);
                    }
                }
            }
            if batch_count < ALBUM_PAGE_SIZE {
                break;
            }
            offset += batch_count;
        }
        Ok(tracks)
    }

    pub fn stream_url(&self, song_id: &str) -> Result<String, String> {
        self.build_url("stream.view", &[("id", song_id)])
    }

    pub fn cover_art_url(&self, cover_id: &str) -> Result<String, String> {
        self.build_url("getCoverArt.view", &[("id", cover_id), ("size", "512")])
    }

    fn song_to_track(&self, song: &Value, folder_id: &str) -> Option<LibraryTrack> {
        let song_id = song.get("id")?.as_str()?;
        let stream_url = self.stream_url(song_id).ok()?;
        let suffix = song
            .get("suffix")
            .and_then(Value::as_str)
            .unwrap_or("mp3");
        let title = song
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("Untitled")
            .to_string();
        let artist = song
            .get("artist")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("Unknown Artist")
            .to_string();
        let album = song
            .get("album")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let genre = song
            .get("genre")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let duration = song.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
        let bit_rate = song
            .get("bitRate")
            .and_then(Value::as_f64)
            .map(|kbps| kbps * 1000.0);
        let sample_rate = song.get("samplingRate").and_then(Value::as_f64);
        let year = song.get("year").and_then(Value::as_f64);
        let track_number = song.get("track").and_then(Value::as_f64);
        let disk_number = song.get("discNumber").and_then(Value::as_f64);
        let bpm = song
            .get("bpm")
            .and_then(Value::as_f64)
            .filter(|&b| b > 0.0);
        let file_size = song.get("size").and_then(Value::as_f64);
        let artwork = song
            .get("coverArt")
            .and_then(Value::as_str)
            .and_then(|cid| self.cover_art_url(cid).ok())
            .map(|src| LibraryArtwork {
                mime_type: "image/jpeg".into(),
                src: Some(src),
                ..Default::default()
            });
        let file_name = song
            .get("path")
            .and_then(Value::as_str)
            .and_then(|p| p.rsplit('/').next())
            .map(str::to_string)
            .unwrap_or_else(|| format!("{title}.{suffix}"));

        Some(LibraryTrack {
            id: make_id(&format!("subsonic:{}:{song_id}", self.base_url)),
            path: stream_url,
            file_name,
            file_size,
            folder_id: folder_id.to_string(),
            title,
            artist,
            album,
            genre,
            year,
            track_number,
            disk_number,
            bpm,
            bpm_source: bpm.map(|_| "metadata".into()),
            duration,
            audio_format: Some(suffix.to_ascii_uppercase()),
            sample_rate,
            bit_rate,
            artwork,
            ..Default::default()
        })
    }

    fn build_url(&self, endpoint: &str, params: &[(&str, &str)]) -> Result<String, String> {
        let mut url = Url::parse(&format!("{}/rest/{endpoint}", self.base_url))
            .map_err(|e| format!("Invalid Subsonic URL: {e}"))?;
        let salt = format!("{:012x}", fastrand::u64(..));
        let token = auth_token(&self.password, &salt);
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("u", &self.username);
            pairs.append_pair("t", &token);
            pairs.append_pair("s", &salt);
            pairs.append_pair("v", API_VERSION);
            pairs.append_pair("c", CLIENT_NAME);
            pairs.append_pair("f", "json");
            for (k, v) in params {
                pairs.append_pair(k, v);
            }
        }
        Ok(url.to_string())
    }

    fn call(&self, endpoint: &str, params: &[(&str, &str)]) -> Result<Value, String> {
        let url = self.build_url(endpoint, params)?;
        let req = HttpRequest::get(url).timeout(Duration::from_secs(15));
        let resp = http_client::send(&req).map_err(|e| e.to_string())?;
        if resp.status >= 400 {
            return Err(format!("Subsonic server returned HTTP {}", resp.status));
        }
        let parsed: Value = serde_json::from_slice(&resp.body)
            .map_err(|e| format!("Invalid Subsonic JSON response: {e}"))?;
        let root = parsed
            .get("subsonic-response")
            .ok_or_else(|| "Missing subsonic-response envelope".to_string())?;
        if root.get("status").and_then(Value::as_str) != Some("ok") {
            let msg = root
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("Subsonic request failed");
            return Err(msg.to_string());
        }
        Ok(root.clone())
    }
}

/// Computes Subsonic's salted MD5 token `hex(md5(password + salt))`.
pub fn auth_token(password: &str, salt: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(password.as_bytes());
    hasher.update(salt.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(32);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn subsonic_md5_token_matches_spec() {
        // Known Subsonic API spec test vector: password="sesame", salt="c19b2d"
        assert_eq!(
            auth_token("sesame", "c19b2d"),
            "26719a1196d2a940705a59634eb18eab"
        );
    }

    #[test]
    fn pings_and_syncs_tracks_from_mock_navidrome_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            for _ in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let target = first_line.split_whitespace().nth(1).unwrap_or("");
                let parsed = Url::parse(&format!("http://localhost{target}")).unwrap();
                let salt = parsed
                    .query_pairs()
                    .find(|(k, _)| k == "s")
                    .map(|(_, v)| v.into_owned())
                    .unwrap();
                let token = parsed
                    .query_pairs()
                    .find(|(k, _)| k == "t")
                    .map(|(_, v)| v.into_owned())
                    .unwrap();
                assert_eq!(token, auth_token("secret", &salt));

                let body = if target.contains("ping.view") {
                    r#"{"subsonic-response":{"status":"ok","version":"1.16.1","type":"navidrome","serverVersion":"0.53.0"}}"#
                } else if target.contains("getAlbumList2.view") {
                    r#"{"subsonic-response":{"status":"ok","albumList2":{"album":[{"id":"alb-1","name":"Homework"}]}}}"#
                } else {
                    r#"{"subsonic-response":{"status":"ok","album":{"id":"alb-1","song":[{"id":"s1","title":"Around the World","artist":"Daft Punk","album":"Homework","duration":429,"bitRate":320,"suffix":"flac","bpm":121,"track":7,"year":1997}]}}}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
        });

        let client = SubsonicClient::new(&format!("http://{addr}"), "edin", "secret");
        let ping = client.ping().unwrap();
        assert!(ping.contains("navidrome"));

        let tracks = client.fetch_tracks("net:sub1").unwrap();
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].title, "Around the World");
        assert_eq!(tracks[0].artist, "Daft Punk");
        assert_eq!(tracks[0].bpm, Some(121.0));
        assert!(tracks[0].path.contains("/rest/stream.view?"));
        handle.join().unwrap();
    }
}
