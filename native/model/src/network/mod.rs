//! Network music sources: Subsonic/OpenSubsonic/Navidrome, Jellyfin, WebDAV, SMB shares, and
//! direct HTTP/HTTPS audio stream URLs.
//!
//! Server definitions live in `network-servers.json` (keeping Electron's `library.sqlite` schema
//! untouched). Synced tracks merge into Playhead's standard SQLite library as folders with id
//! `net:<server_id>`, so sorting, 100k track paging, FTS5 search, playlists, queue, and EQ all
//! work identically across local and network libraries.

pub mod jellyfin;
pub mod smb;
pub mod subsonic;
pub mod webdav;

use std::path::Path;
use std::sync::atomic::AtomicBool;

use playhead_core::http_client::basic_auth_header;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::records::{LibraryFolder, LibraryTrack};
use crate::scan::{scan_folder, ScannedFolder, METADATA_VERSION};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NetworkServerKind {
    Subsonic,
    Jellyfin,
    WebDav,
    Smb,
    DirectUrl,
}

impl NetworkServerKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Subsonic => "Subsonic / Navidrome",
            Self::Jellyfin => "Jellyfin / Emby",
            Self::WebDav => "WebDAV",
            Self::Smb => "SMB Share",
            Self::DirectUrl => "Direct URL",
        }
    }

    pub fn url_placeholder(self) -> &'static str {
        match self {
            Self::Subsonic => "http://nas.local:4533",
            Self::Jellyfin => "http://nas.local:8096",
            Self::WebDav => "https://nas.local/remote.php/dav/files/user/Music",
            Self::Smb => "smb://nas.local/Music",
            Self::DirectUrl => "https://stream.example.com/radio.mp3",
        }
    }

    pub fn needs_credentials(self) -> bool {
        matches!(self, Self::Subsonic | Self::Jellyfin | Self::WebDav)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkServer {
    pub id: String,
    pub name: String,
    pub kind: NetworkServerKind,
    pub url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
}

impl NetworkServer {
    pub fn new(
        kind: NetworkServerKind,
        name: String,
        url: String,
        username: String,
        password: String,
    ) -> Self {
        let clean_name = if name.trim().is_empty() {
            url.trim().to_string()
        } else {
            name.trim().to_string()
        };
        Self {
            id: Uuid::new_v4().to_string(),
            name: clean_name,
            kind,
            url: url.trim().to_string(),
            username: username.trim().to_string(),
            password,
        }
    }

    /// Folder id used when merging this server's tracks into the library.
    pub fn folder_id(&self) -> String {
        format!("net:{}", self.id)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkServerList {
    #[serde(default)]
    pub servers: Vec<NetworkServer>,
}

impl NetworkServerList {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> crate::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut json = serde_json::to_vec_pretty(self)?;
        json.push(b'\n');
        playhead_core::artwork::write_atomically(path, &json)?;
        Ok(())
    }

    /// Returns any HTTP auth headers needed when streaming `track_url` (e.g., Basic Auth for WebDAV).
    pub fn auth_headers_for_url(&self, track_url: &str) -> Vec<(String, String)> {
        for server in &self.servers {
            if server.kind == NetworkServerKind::WebDav
                && !server.username.is_empty()
                && track_url.starts_with(server.url.trim_end_matches('/'))
            {
                return vec![(
                    "Authorization".into(),
                    basic_auth_header(&server.username, &server.password),
                )];
            }
        }
        Vec::new()
    }
}

/// Tests connectivity to any configured network music source.
pub fn test_server(server: &NetworkServer) -> Result<String, String> {
    match server.kind {
        NetworkServerKind::Subsonic => {
            subsonic::SubsonicClient::new(&server.url, &server.username, &server.password).ping()
        }
        NetworkServerKind::Jellyfin => {
            jellyfin::JellyfinClient::new(&server.url, &server.username, &server.password)
                .test_connection()
        }
        NetworkServerKind::WebDav => {
            webdav::test_connection(&server.url, &server.username, &server.password)
        }
        NetworkServerKind::Smb => match smb::resolve_mounted_path(&server.url) {
            Some(path) if path.is_dir() => {
                Ok(format!("Mounted SMB share found at {}", path.display()))
            }
            Some(path) => Err(format!(
                "SMB path {} is not currently reachable.",
                path.display()
            )),
            None => Err(
                "SMB share is not mounted yet. Mount it in Finder/File Manager first, or enter its mounted path."
                    .into(),
            ),
        },
        NetworkServerKind::DirectUrl => {
            let _ = webdav::direct_stream_track(&server.url, Some(&server.name), &server.folder_id())?;
            let req = playhead_core::http_client::HttpRequest::head(&server.url)
                .timeout(std::time::Duration::from_secs(10));
            match playhead_core::http_client::send(&req) {
                Ok(resp) if resp.status < 400 => {
                    Ok(format!("Stream URL reachable (HTTP {}).", resp.status))
                }
                Ok(resp) => Err(format!("Stream URL returned HTTP {}.", resp.status)),
                Err(error) => Err(error.to_string()),
            }
        }
    }
}

/// Fetches tracks from a network source and packages them as a `ScannedFolder` ready to merge into
/// Playhead's SQLite library.
pub fn sync_server(
    server: &NetworkServer,
    extensions: &[String],
    artwork_dir: &Path,
) -> Result<ScannedFolder, String> {
    let folder_id = server.folder_id();
    let tracks: Vec<LibraryTrack> = match server.kind {
        NetworkServerKind::Subsonic => {
            subsonic::SubsonicClient::new(&server.url, &server.username, &server.password)
                .fetch_tracks(&folder_id)?
        }
        NetworkServerKind::Jellyfin => {
            jellyfin::JellyfinClient::new(&server.url, &server.username, &server.password)
                .fetch_tracks(&folder_id)?
        }
        NetworkServerKind::WebDav => webdav::crawl_tracks(
            &server.url,
            &server.username,
            &server.password,
            &folder_id,
            extensions,
        )?,
        NetworkServerKind::Smb => {
            let mounted = smb::resolve_mounted_path(&server.url).ok_or_else(|| {
                "SMB share is not mounted. Mount the share in your OS first, then sync again."
                    .to_string()
            })?;
            let mounted_str = mounted.to_string_lossy().into_owned();
            let scanned = scan_folder(
                &mounted_str,
                &crate::scan::ScanOptions::formats(extensions),
                &Default::default(),
                artwork_dir,
                &AtomicBool::new(false),
                |_| {},
            )
            .map_err(|e| e.to_string())?;
            let tracks: Vec<LibraryTrack> = scanned
                .tracks
                .into_iter()
                .map(|mut t| {
                    t.folder_id = folder_id.clone();
                    t
                })
                .collect();
            tracks
        }
        NetworkServerKind::DirectUrl => {
            vec![webdav::direct_stream_track(
                &server.url,
                Some(&server.name),
                &folder_id,
            )?]
        }
    };

    let folder = LibraryFolder {
        id: folder_id,
        name: server.name.clone(),
        path: server.url.clone(),
        track_ids: tracks.iter().map(|t| t.id.clone()).collect(),
        metadata_version: Some(METADATA_VERSION),
        extra: Default::default(),
    };
    Ok(ScannedFolder { folder, tracks })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_network_servers_and_resolves_webdav_auth_headers() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("network-servers.json");
        let mut list = NetworkServerList::default();
        list.servers.push(NetworkServer::new(
            NetworkServerKind::WebDav,
            "Home NAS".into(),
            "https://nas.local/dav/music".into(),
            "alice".into(),
            "hunter2".into(),
        ));
        list.save(&file).unwrap();

        let loaded = NetworkServerList::load(&file);
        assert_eq!(loaded.servers.len(), 1);
        assert_eq!(loaded.servers[0].name, "Home NAS");
        let headers = loaded.auth_headers_for_url("https://nas.local/dav/music/track.flac");
        assert_eq!(headers.len(), 1);
        assert_eq!(headers[0].0, "Authorization");
        assert!(headers[0].1.starts_with("Basic "));
        assert!(loaded
            .auth_headers_for_url("https://other.example/track.flac")
            .is_empty());
    }
}
