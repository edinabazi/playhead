//! WebDAV folder browser (`PROPFIND`) and direct HTTP/HTTPS audio stream helpers.

use std::collections::VecDeque;
use std::path::Path;
use std::time::Duration;

use playhead_core::http_client::{self, basic_auth_header, HttpRequest};
use url::Url;

use crate::ids::{clean_title, make_id};
use crate::records::LibraryTrack;

const PROPFIND_BODY: &[u8] = br#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:">
  <d:prop>
    <d:resourcetype/>
    <d:getcontentlength/>
    <d:getcontenttype/>
    <d:displayname/>
  </d:prop>
</d:propfind>"#;

const MAX_DIRS: usize = 2_000;

#[derive(Clone, Debug)]
pub struct WebDavEntry {
    pub url: String,
    pub is_dir: bool,
    pub file_name: String,
    pub size: Option<u64>,
}

/// Tests connectivity to a WebDAV directory URL via `PROPFIND Depth: 0`.
pub fn test_connection(
    base_url: &str,
    username: &str,
    password: &str,
) -> Result<String, String> {
    let mut req = HttpRequest::new("PROPFIND", base_url)
        .header("Depth", "0")
        .header("Content-Type", "application/xml; charset=utf-8")
        .timeout(Duration::from_secs(10));
    req.body = Some(PROPFIND_BODY.to_vec());
    if !username.is_empty() {
        req = req.header("Authorization", basic_auth_header(username, password));
    }
    let resp = http_client::send(&req).map_err(|e| e.to_string())?;
    if resp.status == 207 || (200..300).contains(&resp.status) {
        Ok("Connected to WebDAV server.".into())
    } else if resp.status == 401 || resp.status == 403 {
        Err("Authentication failed (check username and password).".into())
    } else {
        Err(format!("WebDAV server returned HTTP {}", resp.status))
    }
}

/// Recursively crawls a WebDAV directory for audio files matching `extensions` (e.g. `".flac"`).
pub fn crawl_tracks(
    base_url: &str,
    username: &str,
    password: &str,
    folder_id: &str,
    extensions: &[String],
) -> Result<Vec<LibraryTrack>, String> {
    let root = normalize_dir_url(base_url)?;
    let exts: Vec<String> = extensions.iter().map(|e| e.to_ascii_lowercase()).collect();
    let mut queue = VecDeque::new();
    queue.push_back(root);
    let mut visited = 0usize;
    let mut tracks = Vec::new();

    while let Some(dir_url) = queue.pop_front() {
        if visited >= MAX_DIRS {
            break;
        }
        visited += 1;
        let entries = propfind_dir(&dir_url, username, password)?;
        for entry in entries {
            if entry.file_name.starts_with('.') || entry.file_name == "__MACOSX" {
                continue;
            }
            if entry.is_dir {
                if let Ok(child) = normalize_dir_url(&entry.url) {
                    if child != dir_url {
                        queue.push_back(child);
                    }
                }
                continue;
            }
            if !matches_extension(&entry.file_name, &exts) {
                continue;
            }
            let (artist, album) = infer_artist_album(&entry.url, base_url);
            let ext = Path::new(&entry.file_name)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_uppercase());
            tracks.push(LibraryTrack {
                id: make_id(&entry.url),
                path: entry.url,
                file_name: entry.file_name.clone(),
                file_size: entry.size.map(|s| s as f64),
                folder_id: folder_id.to_string(),
                title: clean_title(&entry.file_name),
                artist: artist.unwrap_or_else(|| "Unknown Artist".into()),
                album,
                audio_format: ext,
                ..Default::default()
            });
        }
    }
    Ok(tracks)
}

fn propfind_dir(
    dir_url: &Url,
    username: &str,
    password: &str,
) -> Result<Vec<WebDavEntry>, String> {
    let mut req = HttpRequest::new("PROPFIND", dir_url.as_str())
        .header("Depth", "1")
        .header("Content-Type", "application/xml; charset=utf-8")
        .timeout(Duration::from_secs(15));
    req.body = Some(PROPFIND_BODY.to_vec());
    if !username.is_empty() {
        req = req.header("Authorization", basic_auth_header(username, password));
    }
    let resp = http_client::send(&req).map_err(|e| e.to_string())?;
    if resp.status != 207 && !(200..300).contains(&resp.status) {
        return Err(format!("WebDAV PROPFIND failed with HTTP {}", resp.status));
    }
    parse_multistatus(&resp.text(), dir_url)
}

/// Parses a WebDAV RFC 4918 `<multistatus>` XML response into child entries.
pub fn parse_multistatus(xml: &str, base: &Url) -> Result<Vec<WebDavEntry>, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("Invalid WebDAV XML: {e}"))?;
    let base_path = base.path().trim_end_matches('/');
    let mut out = Vec::new();

    for node in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("response"))
    {
        let Some(href_raw) = node
            .children()
            .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("href"))
            .and_then(|n| n.text())
        else {
            continue;
        };
        let Ok(resolved) = base.join(href_raw.trim()) else {
            continue;
        };
        let resolved_path = resolved.path().trim_end_matches('/');
        if resolved_path == base_path {
            // Skip self directory entry returned by Depth: 1.
            continue;
        }
        let is_dir = href_raw.trim().ends_with('/')
            || node.descendants().any(|n| {
                n.is_element() && n.tag_name().name().eq_ignore_ascii_case("collection")
            });
        let size = node
            .descendants()
            .find(|n| {
                n.is_element() && n.tag_name().name().eq_ignore_ascii_case("getcontentlength")
            })
            .and_then(|n| n.text())
            .and_then(|t| t.trim().parse::<u64>().ok());
        let file_name = resolved
            .path_segments()
            .and_then(|mut segs| segs.rfind(|s| !s.is_empty()))
            .map(percent_decode)
            .unwrap_or_default();
        if file_name.is_empty() {
            continue;
        }
        out.push(WebDavEntry {
            url: resolved.to_string(),
            is_dir,
            file_name,
            size,
        });
    }
    Ok(out)
}

/// Builds a `LibraryTrack` for a direct HTTP/HTTPS audio URL (e.g., radio stream or remote file).
pub fn direct_stream_track(url: &str, title: Option<&str>, folder_id: &str) -> Result<LibraryTrack, String> {
    let parsed = Url::parse(url.trim()).map_err(|e| format!("Invalid stream URL: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("Stream URL must start with http:// or https://".into());
    }
    let file_name = parsed
        .path_segments()
        .and_then(|mut segs| segs.rfind(|s| !s.is_empty()))
        .map(percent_decode)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| parsed.host_str().unwrap_or("Network Stream").to_string());
    let display_title = title
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| clean_title(&file_name));
    let ext = Path::new(&file_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_uppercase())
        .or_else(|| Some("STREAM".into()));
    Ok(LibraryTrack {
        id: make_id(parsed.as_str()),
        path: parsed.to_string(),
        file_name,
        folder_id: folder_id.to_string(),
        title: display_title,
        artist: parsed.host_str().unwrap_or("Network Stream").to_string(),
        audio_format: ext,
        ..Default::default()
    })
}

fn normalize_dir_url(raw: &str) -> Result<Url, String> {
    let mut url = Url::parse(raw.trim()).map_err(|e| format!("Invalid WebDAV URL: {e}"))?;
    if !url.path().ends_with('/') {
        let mut p = url.path().to_string();
        p.push('/');
        url.set_path(&p);
    }
    Ok(url)
}

fn matches_extension(file_name: &str, extensions: &[String]) -> bool {
    let Some(dot) = file_name.rfind('.') else {
        return false;
    };
    let ext = file_name[dot..].to_ascii_lowercase();
    extensions.iter().any(|allowed| allowed == &ext)
}

fn infer_artist_album(entry_url: &str, base_url: &str) -> (Option<String>, Option<String>) {
    let Ok(entry) = Url::parse(entry_url) else {
        return (None, None);
    };
    let base_path = Url::parse(base_url)
        .map(|u| u.path().trim_end_matches('/').to_string())
        .unwrap_or_default();
    let rel = entry
        .path()
        .strip_prefix(&base_path)
        .unwrap_or(entry.path())
        .trim_matches('/');
    let parts: Vec<String> = rel
        .split('/')
        .filter(|s| !s.is_empty())
        .map(percent_decode)
        .collect();
    match parts.len() {
        0 | 1 => (None, None),
        2 => (Some(parts[0].clone()), None),
        n => (Some(parts[n - 3].clone()), Some(parts[n - 2].clone())),
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(val) = u8::from_str_radix(
                std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or_default(),
                16,
            ) {
                out.push(val);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn crawls_mock_webdav_server_recursively() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                assert!(req.starts_with("PROPFIND "));
                assert!(req.contains("Authorization: Basic "));
                let xml = if req.contains("PROPFIND /music/Artist/ ") {
                    r#"<?xml version="1.0" encoding="utf-8"?>
                    <d:multistatus xmlns:d="DAV:">
                      <d:response><d:href>/music/Artist/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
                      <d:response><d:href>/music/Artist/Track%20One.flac</d:href><d:propstat><d:prop><d:getcontentlength>4096</d:getcontentlength></d:prop></d:propstat></d:response>
                      <d:response><d:href>/music/Artist/._Track%20One.flac</d:href><d:propstat><d:prop><d:getcontentlength>4096</d:getcontentlength></d:prop></d:propstat></d:response>
                      <d:response><d:href>/music/Artist/.hidden.mp3</d:href><d:propstat><d:prop><d:getcontentlength>1024</d:getcontentlength></d:prop></d:propstat></d:response>
                      <d:response><d:href>/music/Artist/cover.jpg</d:href><d:propstat><d:prop><d:getcontentlength>100</d:getcontentlength></d:prop></d:propstat></d:response>
                    </d:multistatus>"#
                } else {
                    r#"<?xml version="1.0" encoding="utf-8"?>
                    <d:multistatus xmlns:d="DAV:">
                      <d:response><d:href>/music/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
                      <d:response><d:href>/music/Artist/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
                      <d:response><d:href>/music/.Trashes/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
                      <d:response><d:href>/music/__MACOSX/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
                    </d:multistatus>"#
                };
                let resp = format!(
                    "HTTP/1.1 207 Multi-Status\r\nContent-Type: application/xml\r\nContent-Length: {}\r\n\r\n{xml}",
                    xml.len()
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
        });

        let tracks = crawl_tracks(
            &format!("http://{addr}/music"),
            "user",
            "secret",
            "net:dav1",
            &[".flac".into(), ".mp3".into()],
        )
        .unwrap();
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].title, "Track One");
        assert_eq!(tracks[0].artist, "Artist");
        assert_eq!(tracks[0].audio_format.as_deref(), Some("FLAC"));
        assert_eq!(tracks[0].file_size, Some(4096.0));
        handle.join().unwrap();
    }
}
