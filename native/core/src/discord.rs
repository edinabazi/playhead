//! Native Discord Rich Presence over Discord's local IPC socket (`discord-ipc-0..9`), matching
//! `src/main/discord/discord-presence.ts` with zero external crates.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const LISTENING_ACTIVITY_TYPE: u8 = 2;
const RECONNECT_BACKOFF: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq)]
pub struct DiscordActivity {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub position_seconds: f64,
    pub duration_seconds: f64,
}

/// True when a Discord Application ID (`DISCORD_CLIENT_ID`) is configured at build or runtime.
pub fn is_configured() -> bool {
    client_id().is_some()
}

fn client_id() -> Option<String> {
    option_env!("DISCORD_CLIENT_ID")
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| std::env::var("DISCORD_CLIENT_ID").ok().filter(|s| !s.is_empty()))
}

/// Discord rejects text fields outside 2–128 characters.
fn clamp_field(value: &str) -> Option<String> {
    let text = value.trim();
    if text.is_empty() {
        return None;
    }
    if text.chars().count() < 2 {
        Some(format!("{text} "))
    } else {
        Some(text.chars().take(128).collect())
    }
}

fn build_activity_payload(activity: Option<&DiscordActivity>, nonce: u64) -> serde_json::Value {
    let pid = std::process::id();
    let body = match activity {
        None => serde_json::Value::Null,
        Some(a) => {
            let now_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            let mut obj = serde_json::Map::new();
            obj.insert("type".into(), serde_json::json!(LISTENING_ACTIVITY_TYPE));
            if let Some(details) = clamp_field(&a.title) {
                obj.insert("details".into(), serde_json::json!(details));
            }
            if let Some(state) = clamp_field(&a.artist) {
                obj.insert("state".into(), serde_json::json!(state));
            }
            let mut assets = serde_json::Map::new();
            assets.insert("large_image".into(), serde_json::json!("playhead"));
            if let Some(album) = clamp_field(&a.album) {
                assets.insert("large_text".into(), serde_json::json!(album));
            }
            obj.insert("assets".into(), serde_json::Value::Object(assets));
            if a.duration_seconds > 0.0 {
                let start = now_ms - (a.position_seconds.max(0.0) * 1000.0).round() as i64;
                let end = start + (a.duration_seconds * 1000.0).round() as i64;
                obj.insert(
                    "timestamps".into(),
                    serde_json::json!({ "start": start, "end": end }),
                );
            }
            serde_json::Value::Object(obj)
        }
    };
    serde_json::json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": body,
        },
        "nonce": nonce.to_string(),
    })
}

#[cfg(unix)]
mod ipc {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::time::Duration;

    pub struct Socket(UnixStream);

    impl Socket {
        pub fn connect() -> Option<Self> {
            let dirs = [
                std::env::var_os("XDG_RUNTIME_DIR"),
                std::env::var_os("TMPDIR"),
                std::env::var_os("TMP"),
                std::env::var_os("TEMP"),
                Some("/tmp".into()),
            ];
            for dir in dirs.into_iter().flatten() {
                let base = PathBuf::from(dir);
                for slot in 0..10 {
                    let candidate = base.join(format!("discord-ipc-{slot}"));
                    if let Ok(stream) = UnixStream::connect(&candidate) {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                        return Some(Self(stream));
                    }
                }
            }
            None
        }

        pub fn send(&mut self, opcode: u32, payload: &serde_json::Value) -> std::io::Result<()> {
            let bytes = serde_json::to_vec(payload)?;
            let mut header = [0u8; 8];
            header[..4].copy_from_slice(&opcode.to_le_bytes());
            header[4..8].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
            self.0.write_all(&header)?;
            self.0.write_all(&bytes)?;
            self.0.flush()?;
            // Drain the reply frame so Discord doesn't backpressure the socket.
            let mut reply_hdr = [0u8; 8];
            self.0.read_exact(&mut reply_hdr)?;
            let len = u32::from_le_bytes([
                reply_hdr[4],
                reply_hdr[5],
                reply_hdr[6],
                reply_hdr[7],
            ]) as usize;
            if len > 0 && len < 65_536 {
                let mut discard = vec![0u8; len];
                let _ = self.0.read_exact(&mut discard);
            }
            Ok(())
        }
    }
}

#[cfg(not(unix))]
mod ipc {
    pub struct Socket;

    impl Socket {
        pub fn connect() -> Option<Self> {
            None
        }

        pub fn send(&mut self, _opcode: u32, _payload: &serde_json::Value) -> std::io::Result<()> {
            Ok(())
        }
    }
}

#[derive(Default)]
pub struct DiscordClient {
    socket: Option<ipc::Socket>,
    last_failure: Option<Instant>,
    nonce: u64,
}

impl DiscordClient {
    pub fn update(&mut self, activity: Option<&DiscordActivity>) {
        let Some(client_id) = client_id() else {
            return;
        };
        if self.socket.is_none() {
            if self
                .last_failure
                .is_some_and(|at| at.elapsed() < RECONNECT_BACKOFF)
            {
                return;
            }
            let Some(mut sock) = ipc::Socket::connect() else {
                self.last_failure = Some(Instant::now());
                return;
            };
            let handshake = serde_json::json!({ "v": 1, "client_id": client_id });
            if sock.send(0, &handshake).is_err() {
                self.last_failure = Some(Instant::now());
                return;
            }
            self.socket = Some(sock);
        }
        self.nonce = self.nonce.wrapping_add(1);
        let payload = build_activity_payload(activity, self.nonce);
        if let Some(sock) = self.socket.as_mut() {
            if sock.send(1, &payload).is_err() {
                self.socket = None;
                self.last_failure = Some(Instant::now());
            }
        }
    }

    pub fn disconnect(&mut self) {
        if self.socket.is_some() {
            self.update(None);
            self.socket = None;
        }
        self.last_failure = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_discord_fields_to_2_through_128_chars() {
        assert_eq!(clamp_field(""), None);
        assert_eq!(clamp_field("   "), None);
        assert_eq!(clamp_field("X"), Some("X ".into()));
        let long = "a".repeat(200);
        assert_eq!(clamp_field(&long).unwrap().len(), 128);
    }

    #[test]
    fn builds_listening_activity_payload() {
        let payload = build_activity_payload(
            Some(&DiscordActivity {
                title: "Focus".into(),
                artist: "K-LONE".into(),
                album: "Cape Cira".into(),
                position_seconds: 30.0,
                duration_seconds: 240.0,
            }),
            1,
        );
        assert_eq!(payload["cmd"], "SET_ACTIVITY");
        assert_eq!(payload["args"]["activity"]["type"], 2);
        assert_eq!(payload["args"]["activity"]["details"], "Focus");
        assert_eq!(payload["args"]["activity"]["state"], "K-LONE");
        assert_eq!(
            payload["args"]["activity"]["assets"]["large_text"],
            "Cape Cira"
        );
    }
}
