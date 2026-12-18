//! Direct ListenBrainz API client. Credentials never enter a URL or a serialized listen.

use std::{io::Read, time::Duration};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::{Host, Url};

use crate::{
    http_client::{self, HttpRequest},
    lastfm::LastFmTrackPayload,
};

pub const DEFAULT_SERVER: &str = "https://api.listenbrainz.org";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Server,
    Token,
    Retry,
    Rejected,
}

impl Error {
    pub fn message(self) -> &'static str {
        match self {
            Self::Server => "Check the API URL. Use HTTPS, or HTTP on localhost.",
            Self::Token => "Check your ListenBrainz user token and try again.",
            Self::Retry => "Couldn’t reach ListenBrainz. Try again later.",
            Self::Rejected => "Unexpected response. Check the ListenBrainz API URL.",
        }
    }
}

// Deliberately neither Debug nor Serialize.
pub struct Client {
    server: String,
    token: String,
}

impl Client {
    pub fn new(server: &str, token: &str) -> Result<Self, Error> {
        let server = server.trim();
        let url = Url::parse(if server.is_empty() {
            DEFAULT_SERVER
        } else {
            server
        })
        .map_err(|_| Error::Server)?;
        let local = match url.host() {
            Some(Host::Domain("localhost")) => true,
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        };
        if !(url.scheme() == "https" || (url.scheme() == "http" && local))
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(Error::Server);
        }
        let server = url.as_str().trim_end_matches('/');
        let server = server.strip_suffix("/1").unwrap_or(server);
        let token = token.trim();
        if token.is_empty() || !token.bytes().all(|c| c.is_ascii_graphic()) {
            return Err(Error::Token);
        }
        Ok(Self {
            server: server.into(),
            token: token.into(),
        })
    }

    pub fn server(&self) -> &str {
        &self.server
    }
    pub fn token(&self) -> &[u8] {
        self.token.as_bytes()
    }

    fn request(&self, request: HttpRequest) -> Result<Value, Error> {
        let request = request
            .header("Authorization", format!("Token {}", self.token))
            .timeout(Duration::from_secs(10));
        let response = http_client::send_once(&request).map_err(|_| Error::Retry)?;
        match response.status {
            200..=299 => {
                let mut bytes = Vec::new();
                response
                    .reader
                    .take(64 * 1024)
                    .read_to_end(&mut bytes)
                    .map_err(|_| Error::Retry)?;
                if bytes.is_empty() {
                    return Ok(Value::Null);
                }
                serde_json::from_slice(&bytes).map_err(|_| Error::Server)
            }
            401 | 403 => Err(Error::Token),
            408 | 425 | 429 | 500..=599 => Err(Error::Retry),
            400 | 413 | 422 => Err(Error::Rejected),
            _ => Err(Error::Server),
        }
    }

    pub fn validate(&self) -> Result<String, Error> {
        let response = self.request(HttpRequest::get(format!(
            "{}/1/validate-token",
            self.server
        )))?;
        match response["valid"].as_bool() {
            Some(true) => response["user_name"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.contains(&self.token))
                .map(str::to_owned)
                .ok_or(Error::Rejected),
            Some(false) => Err(Error::Token),
            None => Err(Error::Rejected),
        }
    }

    pub fn submit(&self, listen: &Listen) -> Result<(), Error> {
        let body = json!({
            "listen_type": if listen.listened_at.is_some() { "single" } else { "playing_now" },
            "payload": [listen]
        });
        let request = HttpRequest::post(
            format!("{}/1/submit-listens", self.server),
            body.to_string().into_bytes(),
        )
        .header("Content-Type", "application/json");
        let response = self.request(request)?;
        if response.is_null() || response["status"] == "ok" {
            Ok(())
        } else {
            Err(Error::Rejected)
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Listen {
    #[serde(skip_serializing_if = "Option::is_none")]
    listened_at: Option<u64>,
    track_metadata: Value,
}

impl Listen {
    pub fn new(track: &LastFmTrackPayload, duration: f64, listened_at: Option<u64>) -> Self {
        let mut metadata = json!({
            "artist_name": track.artist,
            "track_name": track.track,
            "additional_info": { "media_player": "Playhead", "submission_client": "Playhead" }
        });
        if let Some(album) = &track.album {
            metadata["release_name"] = json!(album);
        }
        if duration.is_finite() && duration > 0.0 {
            metadata["additional_info"]["duration_ms"] = json!((duration * 1000.0).round() as u64);
        }
        Self {
            listened_at,
            track_metadata: metadata,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::thread;

    // Capture the wire format without contacting a real account.
    fn mock(status: u16, body: &'static str) -> (Client, thread::JoinHandle<(String, Vec<u8>)>) {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/brainz/1/", socket.local_addr().unwrap());
        let handle = thread::spawn(move || {
            let (mut stream, _) = socket.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
            }
            let len = headers
                .lines()
                .find_map(|s| s.strip_prefix("Content-Length: "))
                .map_or(0, |n| n.parse().unwrap());
            let mut data = vec![0; len];
            reader.read_exact(&mut data).unwrap();
            write!(
                stream,
                "HTTP/1.1 {status} Test\r\nLocation: /other\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            (headers, data)
        });
        (Client::new(&url, " sample-token ").unwrap(), handle)
    }

    #[test]
    fn validates_token_in_header_and_preserves_custom_base_path() {
        let (client, server) = mock(200, r#"{"valid":true,"user_name":"alice"}"#);
        assert_eq!(client.validate().unwrap(), "alice");
        let (headers, _) = server.join().unwrap();
        assert!(headers.starts_with("GET /brainz/1/validate-token HTTP/1.1\r\n"));
        assert!(headers.contains("Authorization: Token sample-token\r\n"));
        assert_eq!(headers.matches("sample-token").count(), 1);
    }

    #[test]
    fn rejects_invalid_tokens_and_unsafe_urls() {
        assert_eq!(Client::new("", "token").unwrap().server(), DEFAULT_SERVER);
        for url in [
            "http://example.com",
            "https://user:pass@example.com",
            "https://example.com/?key=1",
            "https://example.com/#token",
            "file:///tmp/data",
        ] {
            assert!(matches!(Client::new(url, "token"), Err(Error::Server)));
        }
        for token in ["  ", "a\r\nX-header:x", "a b"] {
            assert!(matches!(Client::new("", token), Err(Error::Token)));
        }
        let (client, server) = mock(200, r#"{"valid":false}"#);
        assert_eq!(client.validate(), Err(Error::Token));
        server.join().unwrap();
    }

    #[test]
    fn distinguishes_retries_and_auth_failures_and_never_follows_redirects() {
        for (status, expected) in [
            (400, Error::Rejected),
            (307, Error::Server),
            (401, Error::Token),
            (403, Error::Token),
            (429, Error::Retry),
            (503, Error::Retry),
        ] {
            let (client, server) = mock(status, "{}");
            assert_eq!(client.validate(), Err(expected));
            server.join().unwrap();
        }
    }

    #[test]
    fn submits_one_listen_with_original_start_time_only_for_completed_plays() {
        let track = LastFmTrackPayload::new("Artist", "Song", Some("Album"), None, 11.5).unwrap();
        for (kind, time) in [("playing_now", None), ("single", Some(1234567890))] {
            let (client, server) = mock(200, r#"{"status":"ok"}"#);
            let listen = Listen::new(&track, 11.5, time);
            let saved = serde_json::to_string(&listen).unwrap();
            assert!(!saved.contains("sample-token"));
            client
                .submit(&serde_json::from_str(&saved).unwrap())
                .unwrap();
            let (headers, body) = server.join().unwrap();
            assert!(headers.starts_with("POST /brainz/1/submit-listens HTTP/1.1\r\n"));
            assert!(headers.contains("Authorization: Token sample-token\r\n"));
            assert!(headers.contains("Content-Type: application/json\r\n"));
            let data: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(data["listen_type"], kind);
            assert_eq!(data["payload"].as_array().unwrap().len(), 1);
            let entry = &data["payload"][0];
            assert_eq!(entry.get("listened_at"), time.map(Value::from).as_ref());
            let meta = &entry["track_metadata"];
            assert_eq!(meta["artist_name"], "Artist");
            assert_eq!(meta["track_name"], "Song");
            assert_eq!(meta["release_name"], "Album");
            assert_eq!(meta["additional_info"]["duration_ms"], 11500);
        }
    }
}
