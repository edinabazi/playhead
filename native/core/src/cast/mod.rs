//! Network audio casting (DLNA / UPnP MediaRenderers and AirPlay receivers).
//!
//! Discovers speakers on the LAN via SSDP and mDNS, hosts an ephemeral LAN HTTP media server for
//! local files (passing through direct HTTP URLs), and controls remote playback, seek, and volume.

pub mod airplay;
pub mod dlna;
pub mod media_server;

use std::path::Path;
#[cfg(not(target_os = "macos"))]
use std::thread;
use std::time::Duration;

use crate::error::Result;
use crate::stream::is_http_url;

use airplay::AirPlayDevice;
use dlna::DlnaDevice;
use media_server::MediaServer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastProtocol {
    Dlna,
    AirPlay,
}

impl CastProtocol {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dlna => "DLNA",
            Self::AirPlay => "AirPlay",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CastDevice {
    Dlna(DlnaDevice),
    AirPlay(AirPlayDevice),
}

impl CastDevice {
    pub fn id(&self) -> &str {
        match self {
            Self::Dlna(d) => &d.id,
            Self::AirPlay(d) => &d.id,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Dlna(d) => &d.name,
            Self::AirPlay(d) => &d.name,
        }
    }

    pub fn host(&self) -> &str {
        match self {
            Self::Dlna(d) => &d.host,
            Self::AirPlay(d) => &d.host,
        }
    }

    pub fn protocol(&self) -> CastProtocol {
        match self {
            Self::Dlna(_) => CastProtocol::Dlna,
            Self::AirPlay(_) => CastProtocol::AirPlay,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct CastTrackMeta {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
}

/// Discovers network speakers on the local network.
///
/// On macOS, AirPlay 2 is handled natively through AVKit (`AVRoutePickerView` + `AVPlayer`), so
/// LAN scanning only queries DLNA/UPnP renderers and avoids listing legacy AirPlay 1 entries or
/// this Mac's own AirPlay Receiver.
pub fn discover_devices(timeout: Duration) -> Vec<CastDevice> {
    #[cfg(target_os = "macos")]
    {
        let mut devices: Vec<CastDevice> = dlna::discover(timeout)
            .into_iter()
            .map(CastDevice::Dlna)
            .collect();
        devices.sort_by_key(|a| a.name().to_lowercase());
        devices
    }
    #[cfg(not(target_os = "macos"))]
    {
        let dlna_handle = thread::spawn(move || dlna::discover(timeout));
        let airplay_handle = thread::spawn(move || airplay::discover(timeout));
        let mut devices = Vec::new();
        if let Ok(found) = dlna_handle.join() {
            devices.extend(found.into_iter().map(CastDevice::Dlna));
        }
        if let Ok(found) = airplay_handle.join() {
            devices.extend(found.into_iter().map(CastDevice::AirPlay));
        }
        devices.sort_by_key(|a| a.name().to_lowercase());
        devices
    }
}

/// Manages an embedded LAN media server and sends playback commands to an active `CastDevice`.
#[derive(Default)]
pub struct CastSession {
    server: Option<MediaServer>,
    active: Option<CastDevice>,
}

impl CastSession {
    pub fn active(&self) -> Option<&CastDevice> {
        self.active.as_ref()
    }

    pub fn select(&mut self, device: Option<CastDevice>) {
        if device.is_none() {
            self.stop();
            self.server = None;
        }
        self.active = device;
    }

    /// Casts a local file or HTTP URL to the currently selected network speaker.
    pub fn cast_track(
        &mut self,
        source: &str,
        meta: &CastTrackMeta,
        start_seconds: f64,
    ) -> Result<()> {
        let Some(device) = self.active.clone() else {
            return Ok(());
        };
        let (media_url, mime) = if is_http_url(source) {
            (source.to_string(), "audio/mpeg".to_string())
        } else {
            if self.server.is_none() {
                self.server = Some(MediaServer::start()?);
            }
            let server = self.server.as_ref().expect("media server started");
            server.publish(Path::new(source), device.host())?
        };
        match &device {
            CastDevice::Dlna(d) => {
                dlna::set_av_transport_uri(
                    d,
                    &media_url,
                    &mime,
                    &meta.title,
                    &meta.artist,
                    &meta.album,
                )?;
                dlna::play(d)?;
                if start_seconds > 1.0 {
                    let _ = dlna::seek(d, start_seconds);
                }
            }
            CastDevice::AirPlay(d) => {
                let frac = if meta.duration > 0.0 {
                    (start_seconds / meta.duration).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                airplay::play_url(d, &media_url, frac)?;
            }
        }
        Ok(())
    }

    pub fn play(&self) -> Result<()> {
        match &self.active {
            Some(CastDevice::Dlna(d)) => dlna::play(d),
            Some(CastDevice::AirPlay(d)) => airplay::set_rate(d, true),
            None => Ok(()),
        }
    }

    pub fn pause(&self) -> Result<()> {
        match &self.active {
            Some(CastDevice::Dlna(d)) => dlna::pause(d),
            Some(CastDevice::AirPlay(d)) => airplay::set_rate(d, false),
            None => Ok(()),
        }
    }

    pub fn seek(&self, seconds: f64) -> Result<()> {
        match &self.active {
            Some(CastDevice::Dlna(d)) => dlna::seek(d, seconds),
            Some(CastDevice::AirPlay(d)) => airplay::scrub(d, seconds),
            None => Ok(()),
        }
    }

    pub fn set_volume(&self, volume: f64) -> Result<()> {
        match &self.active {
            Some(CastDevice::Dlna(d)) => dlna::set_volume(d, volume),
            Some(CastDevice::AirPlay(d)) => airplay::set_volume(d, volume),
            None => Ok(()),
        }
    }

    pub fn set_mute(&self, muted: bool) -> Result<()> {
        match &self.active {
            Some(CastDevice::Dlna(d)) => dlna::set_mute(d, muted),
            Some(CastDevice::AirPlay(d)) => {
                if muted {
                    airplay::set_volume(d, 0.0)
                } else {
                    Ok(())
                }
            }
            None => Ok(()),
        }
    }

    pub fn poll_position(&self) -> Option<(f64, f64)> {
        match &self.active {
            Some(CastDevice::Dlna(d)) => dlna::get_position_info(d)
                .ok()
                .map(|p| (p.position_seconds, p.duration_seconds)),
            _ => None,
        }
    }

    pub fn stop(&mut self) {
        if let Some(device) = &self.active {
            match device {
                CastDevice::Dlna(d) => {
                    let _ = dlna::stop(d);
                }
                CastDevice::AirPlay(d) => {
                    let _ = airplay::stop(d);
                }
            }
        }
        if let Some(server) = &self.server {
            server.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    /// Reads one whole HTTP request: the headers, then exactly `Content-Length` bytes of body.
    /// A single `read` can return before the body arrives, which left the SOAP action out.
    fn read_request(stream: &mut std::net::TcpStream) -> String {
        let mut data = Vec::new();
        let mut buf = [0u8; 8192];
        let header_end = loop {
            if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                break at + 4;
            }
            let n = stream.read(&mut buf).unwrap();
            assert!(n > 0, "connection closed before the headers ended");
            data.extend_from_slice(&buf[..n]);
        };
        let headers = String::from_utf8_lossy(&data[..header_end]).to_ascii_lowercase();
        let length = headers
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(0);
        while data.len() < header_end + length {
            let n = stream.read(&mut buf).unwrap();
            assert!(n > 0, "connection closed before the body ended");
            data.extend_from_slice(&buf[..n]);
        }
        String::from_utf8_lossy(&data).to_string()
    }

    #[test]
    fn casts_local_file_end_to_end_to_mock_dlna_renderer() {
        let dir = std::env::temp_dir().join(format!("playhead-cast-dlna-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let track_file = dir.join("mix.flac");
        let audio_bytes = b"fLaC-fake-audio-payload-for-dlna-test";
        std::fs::write(&track_file, audio_bytes).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let actions: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let fetched_audio: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
        let srv_actions = actions.clone();
        let srv_fetched = fetched_audio.clone();

        let handle = thread::spawn(move || {
            for _ in 0..6 {
                let (mut stream, _) = listener.accept().unwrap();
                let req = read_request(&mut stream);
                let body = if req.starts_with("GET /desc.xml") {
                    r#"<root><device><friendlyName>Living Room Speaker</friendlyName><UDN>uuid:test-speaker</UDN><serviceList>
                           <service><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType><controlURL>/av</controlURL></service>
                           <service><serviceType>urn:schemas-upnp-org:service:RenderingControl:1</serviceType><controlURL>/rc</controlURL></service>
                           </serviceList></device></root>"#.to_string()
                } else if req.contains("SetAVTransportURI") {
                    srv_actions.lock().unwrap().push("SetAVTransportURI".into());
                    // Extract the published media URL from <CurrentURI> and actually fetch it with Range!
                    let start = req.find("<CurrentURI>").unwrap() + 12;
                    let end = req[start..].find("</CurrentURI>").unwrap() + start;
                    let media_url = &req[start..end];
                    let media_resp = crate::http_client::send(
                        &crate::http_client::HttpRequest::get(media_url)
                            .header("Range", "bytes=0-15"),
                    )
                    .unwrap();
                    assert_eq!(media_resp.status, 206);
                    *srv_fetched.lock().unwrap() = media_resp.body;
                    "<s:Envelope/>".into()
                } else if req.contains("#Play\"") {
                    srv_actions.lock().unwrap().push("Play".into());
                    "<s:Envelope/>".into()
                } else if req.contains("#Seek\"") {
                    srv_actions.lock().unwrap().push("Seek".into());
                    "<s:Envelope/>".into()
                } else if req.contains("#GetPositionInfo\"") {
                    srv_actions.lock().unwrap().push("GetPositionInfo".into());
                    r#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><u:GetPositionInfoResponse xmlns:u="urn:schemas-upnp-org:service:AVTransport:1"><RelTime>00:01:23</RelTime><TrackDuration>00:04:10</TrackDuration></u:GetPositionInfoResponse></s:Body></s:Envelope>"#.into()
                } else {
                    srv_actions.lock().unwrap().push("Other".into());
                    r#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"/>"#.into()
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
        });

        let desc_url = format!("http://{addr}/desc.xml");
        let device = dlna::fetch_device_description(&desc_url).unwrap();
        assert_eq!(device.name, "Living Room Speaker");

        let mut session = CastSession::default();
        session.select(Some(CastDevice::Dlna(device)));
        session
            .cast_track(
                &track_file.to_string_lossy(),
                &CastTrackMeta {
                    title: "Test Mix".into(),
                    artist: "DJ Test".into(),
                    album: "Live".into(),
                    duration: 250.0,
                },
                0.0,
            )
            .unwrap();
        session.seek(83.0).unwrap();
        let (pos, dur) = session.poll_position().unwrap();
        assert_eq!(pos, 83.0);
        assert_eq!(dur, 250.0);
        session.stop();

        handle.join().unwrap();
        assert_eq!(&*fetched_audio.lock().unwrap(), &audio_bytes[..16]);
        let recorded = actions.lock().unwrap().clone();
        assert_eq!(
            recorded,
            vec!["SetAVTransportURI", "Play", "Seek", "GetPositionInfo", "Other"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn casts_to_mock_airplay_and_parses_mdns_query() {
        let query = airplay::build_mdns_ptr_query("_airplay._tcp.local");
        assert!(query.len() > 16);
        assert_eq!(query[5], 1); // QDCOUNT = 1

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let seen_srv = seen.clone();
        let handle = thread::spawn(move || {
            for _ in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                let first = req.lines().next().unwrap_or("").to_string();
                seen_srv.lock().unwrap().push(first);
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                    .unwrap();
            }
        });

        let device = AirPlayDevice {
            id: "airplay:test".into(),
            name: "Studio HomePod".into(),
            host: "127.0.0.1".into(),
            port: addr.port(),
        };
        airplay::play_url(&device, "http://127.0.0.1:9999/song.mp3", 0.25).unwrap();
        airplay::set_rate(&device, false).unwrap();
        airplay::scrub(&device, 42.5).unwrap();
        handle.join().unwrap();

        let recorded = seen.lock().unwrap().clone();
        assert!(recorded[0].starts_with("POST /play "));
        assert!(recorded[1].starts_with("POST /rate?value=0.000000 "));
        assert!(recorded[2].starts_with("POST /scrub?position=42.500 "));
    }
}
