//! The open library: the SQLite store, the in-memory shell and the sidebar's counts.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui_kit::{Context, EventEmitter, Task};
use playhead_core::library::LibrarySummary;
use playhead_model::actions::{self, Change, Toast, Tone};
use playhead_model::analysis;
use playhead_model::backup::ImportedBackup;
use playhead_model::bundled;
use playhead_model::library_runtime;
use playhead_model::network::{NetworkServer, NetworkServerList};
use playhead_model::paths::DataPaths;
use playhead_model::records::{LibraryTrack, SelectedSource, SourceType};
use playhead_model::scan::{merge_scanned_folder, ScannedFolder};
use playhead_model::settings::LibraryMode;
use playhead_model::shell::{LibraryShell, ShellKey};
use playhead_model::source;
use playhead_model::store::{FolderTreeNode, Store};

use super::SearchDb;

/// Session-only changes (the queue, track positions, panel state) are written this long after
/// the last one, so a burst of them saves once. With a 100k-track queue each save is megabytes.
const SESSION_SAVE_DELAY: Duration = Duration::from_millis(400);

pub enum LibraryEvent {
    Toast(Toast),
    /// The selected source changed; the track list reloads.
    SourceChanged,
    /// Tracks were added, removed or edited; lists and counts reload.
    TracksChanged,
    /// Non-structural metadata (analysed BPM/key) changed; cached list rows can update in place.
    TrackMetadataUpdated(Vec<LibraryTrack>),
    /// The selected playlist or tag gained, lost or reordered tracks; the track list reloads.
    ListChanged,
}

pub struct LibraryStore {
    store: Store,
    shell: LibraryShell,
    /// O(1) mirror of `shell.favorite_track_ids` for track-row and player renders.
    favorite_set: HashSet<String>,
    network_servers: NetworkServerList,
    summary: LibrarySummary,
    folder_trees: Vec<FolderTreeNode>,
    paths: DataPaths,
    /// A folder scan is running ("Scanning..." in the sidebar).
    scanning: bool,
    search_db: SearchDb,
    /// Settings changed in memory and not yet written.
    session_dirty: bool,
    session_save: Option<Task<()>>,
    runtime_write: Option<Task<()>>,
}

/// SQLite page cache per connection. The core opens with 32 MB, which at 100k tracks fills
/// with pages the OS already caches through mmap; two connections held 64 MB of it.
pub const PAGE_CACHE_KIB: u32 = 8 * 1024;

impl EventEmitter<LibraryEvent> for LibraryStore {}

impl LibraryStore {
    pub fn open(paths: DataPaths) -> playhead_model::Result<Self> {
        let mut store = Store::open_with_cache(&paths.library_db(), PAGE_CACHE_KIB)?;
        store.import_legacy_library(&paths.root)?;
        let mut shell = store.load_shell()?;
        bundled::start(&mut store, &mut shell, bundled::is_bundled())?;
        // Electron keeps the session beside the database and prefers that copy.
        library_runtime::apply(&paths.library_runtime(), &mut shell);
        let mut dirty_keys = Vec::new();
        if !shell.settings.playback.remember_track_positions
            && !shell.settings.session.track_positions.is_empty()
        {
            shell.settings.session.track_positions.clear();
            dirty_keys.push(ShellKey::Settings);
        }
        if source::normalize_for_mode(&mut shell) {
            dirty_keys.push(ShellKey::SelectedSource);
        }
        if !dirty_keys.is_empty() {
            store.save(&shell, &dirty_keys)?;
            library_runtime::write(&paths.library_runtime(), &shell)?;
        }
        let summary = store.summary()?;
        let folder_trees = store.folder_trees()?;
        let favorite_set = shell.favorite_track_ids.iter().cloned().collect();
        let network_servers = NetworkServerList::load(&paths.network_servers());
        Ok(Self {
            store,
            shell,
            favorite_set,
            network_servers,
            summary,
            folder_trees,
            search_db: SearchDb::new(paths.library_db()),
            paths,
            scanning: false,
            session_dirty: false,
            session_save: None,
            runtime_write: None,
        })
    }

    pub fn network_servers(&self) -> &[NetworkServer] {
        &self.network_servers.servers
    }

    pub fn auth_headers_for_url(&self, url: &str) -> Vec<(String, String)> {
        self.network_servers.auth_headers_for_url(url)
    }

    pub fn add_network_server(&mut self, server: NetworkServer, cx: &mut Context<Self>) {
        self.network_servers.servers.retain(|s| s.id != server.id);
        self.network_servers.servers.push(server);
        if let Err(error) = self.network_servers.save(&self.paths.network_servers()) {
            self.toast_error(format!("Could not save network sources: {error}"), cx);
        }
        cx.notify();
    }

    pub fn remove_network_server(
        &mut self,
        server_id: &str,
        cx: &mut Context<Self>,
    ) -> Vec<String> {
        let folder_id = self
            .network_servers
            .servers
            .iter()
            .find(|s| s.id == server_id)
            .map(NetworkServer::folder_id);
        self.network_servers.servers.retain(|s| s.id != server_id);
        if let Err(error) = self.network_servers.save(&self.paths.network_servers()) {
            self.toast_error(format!("Could not save network sources: {error}"), cx);
        }
        let removed = match folder_id {
            Some(fid) if self.shell.folder(&fid).is_some() => self.remove_folder(&fid, cx),
            _ => Vec::new(),
        };
        cx.notify();
        removed
    }

    pub fn is_favorite(&self, track_id: &str) -> bool {
        self.favorite_set.contains(track_id)
    }

    fn sync_favorites(&mut self) {
        self.favorite_set.clear();
        self.favorite_set
            .extend(self.shell.favorite_track_ids.iter().cloned());
    }

    pub fn shell(&self) -> &LibraryShell {
        &self.shell
    }

    pub fn paths(&self) -> &DataPaths {
        &self.paths
    }

    /// The search connection; cloning it is cheap.
    pub fn search_db(&self) -> &SearchDb {
        &self.search_db
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn summary(&self) -> &LibrarySummary {
        &self.summary
    }

    /// Records a playback event in SQLite play history and refreshes the Recently Played count.
    pub fn record_play(&mut self, track_id: &str, cx: &mut Context<Self>) {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        if let Err(error) = self.store.record_play(track_id, now_ms) {
            log::warn!("could not record play history for {track_id}: {error}");
            return;
        }
        self.refresh_counts();
        if self
            .shell
            .selected_source
            .as_ref()
            .is_some_and(|src| src.kind == playhead_model::records::SourceType::RecentlyPlayed)
        {
            cx.emit(LibraryEvent::ListChanged);
        }
        cx.notify();
    }

    /// Empties Recently Played.
    pub fn clear_play_history(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = self.store.clear_play_history() {
            log::warn!("could not clear play history: {error}");
            return;
        }
        self.refresh_counts();
        if self
            .shell
            .selected_source
            .as_ref()
            .is_some_and(|src| src.kind == playhead_model::records::SourceType::RecentlyPlayed)
        {
            cx.emit(LibraryEvent::ListChanged);
        }
        cx.notify();
    }

    /// Relinks one or more moved local tracks in SQLite, preserving their IDs, playlists,
    /// favorites, tags, hot cues, and play history. Returns how many tracks were updated.
    pub fn relink_tracks(&mut self, pairs: &[(String, String)], cx: &mut Context<Self>) -> usize {
        let mut updated = 0usize;
        for (id, path) in pairs {
            match self.store.relink_track_path(id, path) {
                Ok(true) => updated += 1,
                Ok(false) => {}
                Err(error) => log::warn!("could not relink track {id} to {path}: {error}"),
            }
        }
        if updated > 0 {
            self.refresh_counts();
            cx.emit(LibraryEvent::TracksChanged);
            cx.notify();
        }
        updated
    }

    /// Removes `ids` from SQLite and every folder, playlist, tag, favorite, marker, and key entry
    /// without touching the audio files on disk.
    pub fn delete_tracks_from_library(&mut self, ids: &[String], cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        let change = playhead_model::actions::remove_tracks(&mut self.shell, ids);
        if let Err(error) = self.store.save_tracks(&[], ids) {
            self.toast_error(format!("Could not remove tracks: {error}"), cx);
            return;
        }
        self.commit(change, cx);
        self.refresh_counts();
        cx.emit(LibraryEvent::TracksChanged);
        cx.notify();
    }

    pub fn folder_trees(&self) -> &[FolderTreeNode] {
        &self.folder_trees
    }

    /// Runs an action on the shell, saves what it changed and shows its toast.
    pub fn update(
        &mut self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut LibraryShell) -> Change,
    ) {
        let before = self.shell.selected_source.clone();
        let change = action(&mut self.shell);
        self.commit(change, cx);
        if self.shell.selected_source != before {
            cx.emit(LibraryEvent::SourceChanged);
        }
    }

    fn commit(&mut self, change: Change, cx: &mut Context<Self>) {
        if change.keys == [ShellKey::Settings] {
            self.defer_session_save(cx);
        } else {
            let mut keys = change.keys.clone();
            if std::mem::take(&mut self.session_dirty) && !keys.contains(&ShellKey::Settings) {
                keys.push(ShellKey::Settings);
            }
            self.save(&keys, cx);
        }
        if change.keys.contains(&ShellKey::FavoriteTrackIds) {
            self.sync_favorites();
        }
        if change
            .keys
            .iter()
            .any(|key| matches!(key, ShellKey::Folders | ShellKey::FavoriteTrackIds))
        {
            self.refresh_counts();
        }
        if change.keys.contains(&ShellKey::Folders) {
            cx.emit(LibraryEvent::TracksChanged);
        } else if self.selected_list_changed(&change.keys) {
            cx.emit(LibraryEvent::ListChanged);
        }
        if let Some(toast) = change.toast {
            cx.emit(LibraryEvent::Toast(toast));
        }
        cx.notify();
    }

    fn selected_list_changed(&self, keys: &[ShellKey]) -> bool {
        let Some(source) = &self.shell.selected_source else {
            return false;
        };
        match source.kind {
            SourceType::Playlist => keys.contains(&ShellKey::Playlists),
            SourceType::Tag => keys.contains(&ShellKey::Tags),
            SourceType::SmartPlaylist => keys.iter().any(|key| {
                matches!(
                    key,
                    ShellKey::SmartPlaylists | ShellKey::Tags | ShellKey::FavoriteTrackIds
                )
            }),
            _ => false,
        }
    }

    /// Removes a folder and its tracks from Playhead (never the files). Returns the removed
    /// track ids so playback can let go of one that was playing.
    pub fn remove_folder(&mut self, folder_id: &str, cx: &mut Context<Self>) -> Vec<String> {
        let before = self.shell.selected_source.clone();
        let (change, removed) = actions::remove_folder(&mut self.shell, folder_id);
        if let Err(error) = self.store.save_tracks(&[], &removed) {
            self.toast_error(format!("Could not remove the folder's tracks: {error}"), cx);
        }
        self.commit(change, cx);
        if self.shell.selected_source != before {
            cx.emit(LibraryEvent::SourceChanged);
        }
        removed
    }

    /// Stores a track read again from its file (after a tag edit) and refreshes the lists.
    pub fn save_track(&mut self, track: LibraryTrack, cx: &mut Context<Self>) {
        if let Err(error) = self.store.save_tracks(&[track], &[]) {
            self.toast_error(format!("Could not save the track: {error}"), cx);
            return;
        }
        cx.emit(LibraryEvent::TracksChanged);
        cx.notify();
    }

    pub fn scanning(&self) -> bool {
        self.scanning
    }

    pub fn set_scanning(&mut self, scanning: bool, cx: &mut Context<Self>) {
        self.scanning = scanning;
        cx.notify();
    }

    /// Puts a finished folder scan into the library. `select` shows the folder (or the whole
    /// library in library mode), as adding a folder does in Electron.
    pub fn apply_scan(
        &mut self,
        scanned: ScannedFolder,
        previous: &HashMap<String, LibraryTrack>,
        select: bool,
        cx: &mut Context<Self>,
    ) {
        let before = self.shell.selected_source.clone();
        let library_mode = self.shell.settings.library.mode == LibraryMode::Library;
        let merged =
            merge_scanned_folder(&mut self.shell, scanned, previous, select && !library_mode);
        let mut change = merged.change;
        if select && library_mode {
            self.shell.selected_source = Some(SelectedSource::new(SourceType::LibraryTracks, None));
            change.keys.push(ShellKey::SelectedSource);
        }
        if !merged.upserts.is_empty() || !merged.deletes.is_empty() {
            if let Err(error) = self.store.save_tracks(&merged.upserts, &merged.deletes) {
                self.toast_error(format!("Could not save the scanned tracks: {error}"), cx);
            }
        }
        let emitted_tracks = change.keys.contains(&ShellKey::Folders);
        self.commit(change, cx);
        if !emitted_tracks {
            cx.emit(LibraryEvent::TracksChanged);
        }
        if self.shell.selected_source != before {
            cx.emit(LibraryEvent::SourceChanged);
        }
    }

    pub fn select(&mut self, source: SelectedSource, cx: &mut Context<Self>) {
        if self.shell.selected_source.as_ref() == Some(&source) {
            return;
        }
        self.update(cx, |shell| {
            shell.selected_source = Some(source);
            Change::keys(&[ShellKey::SelectedSource])
        });
    }

    /// Saves session settings (selection, columns, queue) without a toast.
    pub fn update_session(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut LibraryShell)) {
        edit(&mut self.shell);
        self.commit(Change::keys(&[ShellKey::Settings]), cx);
    }

    /// Saves BPMs and keys found by background analysis, then patches visible lists in place.
    pub fn apply_analysis(
        &mut self,
        bpms: &[(String, u32)],
        keys: Vec<(String, String)>,
        cx: &mut Context<Self>,
    ) {
        let mut updated_tracks = Vec::new();
        if !bpms.is_empty() {
            let mut bpm_map: HashMap<&str, u32> = HashMap::with_capacity(bpms.len());
            for (id, bpm) in bpms {
                bpm_map.insert(id.as_str(), *bpm);
            }
            let ids: Vec<String> = bpm_map.keys().map(|id| (*id).to_string()).collect();
            let mut tracks = self.store.tracks_by_ids(&ids).unwrap_or_default();
            tracks.retain_mut(|track| {
                bpm_map
                    .get(track.id.as_str())
                    .is_some_and(|&bpm| analysis::apply_bpm(track, bpm))
            });
            if !tracks.is_empty() {
                match self.store.save_tracks(&tracks, &[]) {
                    Ok(()) => updated_tracks = tracks,
                    Err(error) => self.toast_error(format!("Could not save the BPM: {error}"), cx),
                }
            }
        }
        let mut keys_changed = false;
        for (id, key) in keys {
            keys_changed |= analysis::apply_key(&mut self.shell, &id, key).is_some();
        }
        if keys_changed {
            self.save(&[ShellKey::TrackKeys], cx);
        }
        if !updated_tracks.is_empty() || keys_changed {
            cx.emit(LibraryEvent::TrackMetadataUpdated(updated_tracks));
            cx.notify();
        }
    }

    /// Replaces the whole library with a backup, as Electron's import does.
    pub fn import_backup(
        &mut self,
        mut backup: ImportedBackup,
        cx: &mut Context<Self>,
    ) -> playhead_model::Result<()> {
        backup.keep_usage_data_off(&self.shell);
        self.session_save = None;
        self.session_dirty = false;
        self.store.replace_all(&backup)?;
        self.shell = backup.shell;
        self.sync_favorites();
        if source::normalize_for_mode(&mut self.shell) {
            self.store.save(&self.shell, &[ShellKey::SelectedSource])?;
        }
        library_runtime::write(&self.paths.library_runtime(), &self.shell)?;
        self.refresh_counts();
        cx.emit(LibraryEvent::SourceChanged);
        cx.emit(LibraryEvent::TracksChanged);
        cx.notify();
        Ok(())
    }

    fn defer_session_save(&mut self, cx: &mut Context<Self>) {
        self.session_dirty = true;
        if self.session_save.is_some() {
            return;
        }
        self.session_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SESSION_SAVE_DELAY).await;
            let _ = this.update(cx, |this, cx| {
                this.session_save = None;
                this.flush_async(cx);
            });
        }));
    }

    /// Writes deferred session changes with the runtime JSON file offloaded to a background thread.
    fn flush_async(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.session_dirty) {
            return;
        }
        if let Err(error) = self.store.save(&self.shell, &[ShellKey::Settings]) {
            self.toast_error(format!("Could not save the library: {error}"), cx);
            return;
        }
        let runtime_path = self.paths.library_runtime();
        let selected_source = self.shell.selected_source.clone();
        let session = self.shell.settings.session.clone();
        self.runtime_write = Some(cx.background_executor().spawn(async move {
            let mut snapshot = LibraryShell {
                selected_source,
                ..Default::default()
            };
            snapshot.settings.session = session;
            if let Err(error) = library_runtime::write(&runtime_path, &snapshot) {
                log::warn!("could not write library-runtime.json: {error}");
            }
        }));
    }

    /// Writes session changes that are still waiting synchronously; called on quit.
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        self.runtime_write = None;
        if !std::mem::take(&mut self.session_dirty) {
            return;
        }
        self.save(&[ShellKey::Settings], cx);
    }

    /// Writes `keys` to the database, and the session file when the session or the selected
    /// source is among them.
    fn save(&mut self, keys: &[ShellKey], cx: &mut Context<Self>) {
        let mut result = self.store.save(&self.shell, keys);
        if result.is_ok()
            && keys
                .iter()
                .any(|key| matches!(key, ShellKey::Settings | ShellKey::SelectedSource))
        {
            result = library_runtime::write(&self.paths.library_runtime(), &self.shell);
        }
        if let Err(error) = result {
            self.toast_error(format!("Could not save the library: {error}"), cx);
        }
    }

    pub fn refresh_counts(&mut self) {
        if let Ok(summary) = self.store.summary() {
            self.summary = summary;
        }
        if let Ok(trees) = self.store.folder_trees() {
            self.folder_trees = trees;
        }
    }

    pub fn toast_error(&self, text: String, cx: &mut Context<Self>) {
        self.toast(text, Tone::Error, cx);
    }

    pub fn toast(&self, text: String, tone: Tone, cx: &mut Context<Self>) {
        cx.emit(LibraryEvent::Toast(Toast::Message { text, tone }));
    }
}
