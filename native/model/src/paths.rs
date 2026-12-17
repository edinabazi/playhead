//! Where Playhead keeps its data.

use std::path::PathBuf;

/// Environment variable that points both apps at another data folder (used for scratch copies).
pub const USER_DATA_ENV: &str = "PLAYHEAD_USER_DATA_DIR";

/// Electron's `app.getPath("userData")` is `<appData>/<productName>`, and `appData` is the
/// platform config folder: `~/Library/Application Support` on macOS, `%APPDATA%` on Windows and
/// `~/.config` on Linux. `dirs::config_dir` returns the same folders.
pub fn user_data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os(USER_DATA_ENV).filter(|value| !value.is_empty()) {
        return PathBuf::from(dir);
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Playhead")
}

/// Where save dialogs start when nothing better is known: Documents, else home.
pub fn documents_dir() -> PathBuf {
    dirs::document_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Paths inside the data folder that both apps share.
#[derive(Clone, Debug)]
pub struct DataPaths {
    pub root: PathBuf,
}

impl DataPaths {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn resolve() -> Self {
        Self::new(user_data_dir())
    }

    pub fn library_db(&self) -> PathBuf {
        self.root.join("library.sqlite")
    }

    pub fn window_state(&self) -> PathBuf {
        self.root.join("window-state.json")
    }

    pub fn waveforms(&self) -> PathBuf {
        self.root.join("waveforms")
    }

    pub fn bpm(&self) -> PathBuf {
        self.root.join("bpm")
    }

    pub fn artwork(&self) -> PathBuf {
        self.root.join("artwork")
    }

    /// The native app's own volume and mute (Electron keeps those in renderer storage).
    pub fn native_runtime(&self) -> PathBuf {
        self.root.join("native-runtime.json")
    }

    /// Lyrics files chosen for tracks, by track id.
    pub fn lyrics_files(&self) -> PathBuf {
        self.root.join("lyrics-files.json")
    }

    /// Electron's selected source and session, shared by both apps.
    pub fn library_runtime(&self) -> PathBuf {
        self.root.join("library-runtime.json")
    }

    /// Configured network music servers (Subsonic, Jellyfin, WebDAV, SMB, Direct URLs).
    pub fn network_servers(&self) -> PathBuf {
        self.root.join("network-servers.json")
    }

    /// Last.fm session and pending auth token (matches Electron's `lastfm.json`).
    pub fn lastfm_state(&self) -> PathBuf {
        self.root.join("lastfm.json")
    }

    /// Device-local account, sharing choices and pending listens. Tokens live in the OS keychain.
    pub fn listenbrainz_state(&self) -> PathBuf {
        self.root.join("listenbrainz.json")
    }

    /// Offline queue of Last.fm scrobbles and loves (matches Electron's `lastfm-queue.json`).
    pub fn lastfm_queue(&self) -> PathBuf {
        self.root.join("lastfm-queue.json")
    }

    /// SoundCloud OAuth session and pending PKCE state (matches Electron's `soundcloud.json`).
    pub fn soundcloud_state(&self) -> PathBuf {
        self.root.join("soundcloud.json")
    }

    /// Anonymous PostHog telemetry state (matches Electron's `telemetry.json`).
    pub fn telemetry_state(&self) -> PathBuf {
        self.root.join("telemetry.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_paths_match_electron_file_names() {
        let paths = DataPaths::new(PathBuf::from("/data"));
        assert_eq!(paths.library_db(), PathBuf::from("/data/library.sqlite"));
        assert_eq!(
            paths.window_state(),
            PathBuf::from("/data/window-state.json")
        );
        assert_eq!(paths.waveforms(), PathBuf::from("/data/waveforms"));
    }
}
