//! Typed access to `library.sqlite` through the core database.

mod legacy;

use std::path::Path;

use playhead_core::library::{
    AlbumPage, ArtistPage, LibraryDb, LibraryPatch, LibrarySummary, TrackQuery,
};
use serde::Deserialize;

use crate::error::Result;
use crate::records::LibraryTrack;
use crate::shell::{LibraryShell, ShellKey};

/// One page of tracks from a query.
#[derive(Clone, Debug, Default)]
pub struct TrackPage {
    pub total: u64,
    pub total_duration: f64,
    pub tracks: Vec<LibraryTrack>,
}

/// A folder and its subfolders with track counts, for the sidebar tree.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderTreeNode {
    pub path: String,
    pub name: String,
    #[serde(alias = "track_count")]
    pub track_count: u64,
    #[serde(default, alias = "direct_track_count")]
    pub direct_track_count: u64,
    #[serde(default)]
    pub children: Vec<FolderTreeNode>,
}

pub struct Store {
    db: LibraryDb,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self {
            db: LibraryDb::open(path)?,
        })
    }

    /// Opens the database with a page cache of `cache_kib` KiB instead of the core's 32 MB.
    pub fn open_with_cache(path: &Path, cache_kib: u32) -> Result<Self> {
        let store = Self::open(path)?;
        store.db.set_cache_size_kib(cache_kib)?;
        Ok(store)
    }

    pub fn load_shell(&self) -> Result<LibraryShell> {
        Ok(LibraryShell::parse(&self.db.load_shell_json()?)?)
    }

    /// Whether `key` was ever saved. What was not has its default in the shell.
    pub fn has(&self, key: ShellKey) -> Result<bool> {
        Ok(self.db.has_state(key.as_str())?)
    }

    /// Writes the given keys of `shell` in one transaction.
    pub fn save(&mut self, shell: &LibraryShell, keys: &[ShellKey]) -> Result<()> {
        if keys.is_empty() {
            return Ok(());
        }
        let mut state = Vec::with_capacity(keys.len());
        for key in keys {
            state.push((key.as_str().to_string(), shell.key_json(*key)?));
        }
        self.db.apply(&LibraryPatch {
            state,
            ..Default::default()
        })?;
        Ok(())
    }

    /// The whole stored library as compact JSON, tracks included, for a backup.
    pub fn export_json(&self) -> Result<String> {
        Ok(self.db.load_json()?)
    }

    /// Replaces the whole library with a backup's tracks and state.
    pub fn replace_all(&mut self, backup: &crate::backup::ImportedBackup) -> Result<()> {
        self.db.apply(&LibraryPatch {
            replace_tracks: true,
            upserts: backup.tracks.clone(),
            deletes: Vec::new(),
            state: backup.state()?,
        })?;
        Ok(())
    }

    /// Writes changed tracks (analysis results, tag edits) and removes deleted ones.
    pub fn save_tracks(&mut self, upserts: &[LibraryTrack], deletes: &[String]) -> Result<()> {
        let mut rows = Vec::with_capacity(upserts.len());
        for track in upserts {
            rows.push((track.id.clone(), serde_json::to_string(track)?));
        }
        self.db.apply(&LibraryPatch {
            upserts: rows,
            deletes: deletes.to_vec(),
            ..Default::default()
        })?;
        Ok(())
    }

    pub fn query_tracks(&self, query: &TrackQuery) -> Result<TrackPage> {
        let page = self.db.query_tracks(query)?;
        Ok(TrackPage {
            total: page.total,
            total_duration: page.total_duration,
            tracks: parse_tracks(&page.tracks)?,
        })
    }

    pub fn query_track_ids(&self, query: &TrackQuery) -> Result<Vec<String>> {
        Ok(self.db.query_track_ids(query)?)
    }

    pub fn track_index(&self, query: &TrackQuery, track_id: &str) -> Result<Option<u64>> {
        Ok(self.db.query_track_index(query, track_id)?)
    }

    pub fn tracks_by_ids(&self, ids: &[String]) -> Result<Vec<LibraryTrack>> {
        parse_tracks(&self.db.get_tracks_by_ids(ids)?)
    }

    /// Artist and album of each track, for spreading them apart when shuffling.
    pub fn shuffle_keys(&self, ids: &[String]) -> Result<crate::queue::ShuffleKeys> {
        Ok(self
            .db
            .get_artist_album_by_ids(ids)?
            .into_iter()
            .map(|(id, artist, album)| (id, crate::queue::shuffle_key(&artist, &album)))
            .collect())
    }

    pub fn track(&self, id: &str) -> Result<Option<LibraryTrack>> {
        Ok(self.tracks_by_ids(&[id.to_string()])?.into_iter().next())
    }

    /// Looks up a track in the library by its file path (also trying canonicalized path with any
    /// Windows `\\?\` verbatim prefix removed, so symlinks and 8.3 Explorer paths match).
    pub fn track_by_path(&self, path: &Path) -> Result<Option<LibraryTrack>> {
        let raw = path.to_string_lossy();
        if let Some(json) = self.db.get_track_by_path(&raw)? {
            return Ok(Some(serde_json::from_str(&json)?));
        }
        if let Ok(canonical) = std::fs::canonicalize(path) {
            let canon_str = canonical.to_string_lossy();
            let cleaned = canon_str.strip_prefix(r"\\?\").unwrap_or(&canon_str);
            if cleaned != raw.as_ref() {
                if let Some(json) = self.db.get_track_by_path(cleaned)? {
                    return Ok(Some(serde_json::from_str(&json)?));
                }
            }
        }
        Ok(None)
    }

    pub fn artists(&self, search: Option<&str>, offset: u64, limit: u64) -> Result<ArtistPage> {
        Ok(self.db.list_artists(search, offset, limit)?)
    }

    pub fn albums(&self, search: Option<&str>, offset: u64, limit: u64) -> Result<AlbumPage> {
        Ok(self.db.list_albums(search, offset, limit)?)
    }

    pub fn summary(&self) -> Result<LibrarySummary> {
        Ok(self.db.library_summary()?)
    }

    pub fn folder_trees(&self) -> Result<Vec<FolderTreeNode>> {
        Ok(serde_json::from_str(&self.db.get_folder_trees_json()?)?)
    }

    pub fn count_smart_draft(&self, match_mode: &str, rules_json: &str) -> Result<u64> {
        Ok(self
            .db
            .count_smart_playlist_draft(match_mode, rules_json, None)?)
    }

    pub fn duplicate_groups(&self) -> Result<Vec<Vec<LibraryTrack>>> {
        self.db
            .find_duplicate_groups()?
            .iter()
            .map(|group| parse_tracks(group))
            .collect()
    }

    /// How many sets of duplicates there are, without loading them.
    pub fn duplicate_count(&self) -> Result<usize> {
        Ok(self.db.count_duplicate_groups()?)
    }

    pub fn clear_play_history(&self) -> Result<()> {
        Ok(self.db.clear_play_history()?)
    }

    pub fn record_play(&self, track_id: &str, played_at_ms: i64) -> Result<()> {
        Ok(self.db.record_play(track_id, played_at_ms)?)
    }

    pub fn all_track_paths(&self) -> Result<Vec<(String, String)>> {
        Ok(self.db.all_track_paths()?)
    }

    pub fn hidden_track_folder_ids(&self) -> Result<Vec<String>> {
        Ok(self.db.hidden_track_folder_ids()?)
    }

    pub fn relink_track_path(&self, track_id: &str, new_path: &str) -> Result<bool> {
        Ok(self.db.relink_track_path(track_id, new_path)?)
    }
}

fn parse_tracks(rows: &[String]) -> Result<Vec<LibraryTrack>> {
    let mut tracks = Vec::with_capacity(rows.len());
    for row in rows {
        tracks.push(serde_json::from_str(row)?);
    }
    Ok(tracks)
}
