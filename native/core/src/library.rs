//! SQLite persistence and indexed query engine for the library.
//!
//! Tracks keep their full opaque JSON document (so `load_json` remains 100% compatible with the
//! current Electron renderer) alongside indexed scalar columns and relational membership tables
//! (`favorite_tracks`, `tag_tracks`, `playlist_tracks`, `folder_tracks`, `track_keys`). Any UI
//! can query filtered, sorted, searched, or smart-playlist track pages in a few milliseconds even
//! at 100k+ tracks without loading the whole library into memory.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::functions::FunctionFlags;
use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use crate::error::Result;

const SCHEMA_VERSION: &str = "3";
const UNKNOWN_ARTIST: &str = "Unknown Artist";
const UNKNOWN_ALBUM: &str = "Unknown Album";
const DAY_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

pub struct LibraryDb {
    connection: Connection,
}

/// Changes to apply in one transaction.
#[derive(Debug, Default)]
pub struct LibraryPatch {
    /// Drop every stored track before applying `upserts` (full saves, imports, migration).
    pub replace_tracks: bool,
    /// `(track id, track JSON)`.
    pub upserts: Vec<(String, String)>,
    pub deletes: Vec<String>,
    /// `(LibraryState key, JSON value)` for every other top-level key that changed.
    pub state: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackQuery {
    /// `"library-tracks"`, `"library-artist"`, `"library-album"`, `"loved"`, `"tag"`,
    /// `"folder"`, `"playlist"`, or `"smart-playlist"`.
    pub source_type: String,
    pub source_id: Option<String>,
    /// Optional subfolder filter when `source_type == "folder"`.
    pub subfolder_path: Option<String>,
    /// When `subfolder_path` is set, include tracks in nested directories (defaults to `true`).
    pub include_subfolders: Option<bool>,
    /// Case-insensitive multi-token search string.
    pub search: Option<String>,
    /// Column to sort by: `title`, `artist`, `album`, `albumArtist`, `genre`, `disc`, `year`,
    /// `composer`, `bpm`, `key`, `duration`. Omit for the source's default order.
    pub sort_column: Option<String>,
    /// `"asc"` (default) or `"desc"`.
    pub sort_direction: Option<String>,
    pub offset: Option<u64>,
    pub limit: Option<u64>,
    /// Skip the `COUNT(*)` / `SUM(duration)` query (used when scrolling past page 0).
    pub skip_count: Option<bool>,
    /// Override current timestamp (epoch ms) for deterministic `inLastDays` smart-playlist queries.
    pub now_ms: Option<i64>,
    /// Optional harmonic match filter: uppercase compatible key labels (matched against `track_keys`).
    #[serde(default)]
    pub match_keys: Option<Vec<String>>,
    /// Optional BPM match filter: inclusive `(min, max)` BPM ranges (1×, half-time, double-time).
    #[serde(default)]
    pub match_bpm_ranges: Option<Vec<(f64, f64)>>,
    /// Track ID that always passes the harmonic/BPM filter when active (typically the playing track).
    #[serde(default)]
    pub always_include_track_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackPage {
    pub total: u64,
    pub total_duration: f64,
    /// Raw track JSON objects for the requested slice.
    pub tracks: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistSummary {
    pub id: String,
    pub name: String,
    pub track_count: u64,
    pub artwork_src: Option<String>,
    pub artwork_srcs: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistPage {
    pub total: u64,
    pub items: Vec<ArtistSummary>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumSummary {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub year: Option<i64>,
    pub track_count: u64,
    pub artwork_src: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumPage {
    pub total: u64,
    pub items: Vec<AlbumSummary>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibrarySummary {
    pub track_count: u64,
    pub artist_count: u64,
    pub album_count: u64,
    pub favorite_count: u64,
    #[serde(default)]
    pub recently_played_count: u64,
    pub total_duration: f64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IndexedTrackFields {
    #[serde(default)]
    folder_id: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    file_name: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    album: Option<String>,
    album_artist: Option<String>,
    genre: Option<String>,
    composer: Option<String>,
    disc: Option<String>,
    audio_format: Option<String>,
    year: Option<f64>,
    track_number: Option<f64>,
    disk_number: Option<f64>,
    bpm: Option<f64>,
    #[serde(default)]
    duration: f64,
    file_modified_at: Option<f64>,
    file_created_at: Option<i64>,
    artwork: Option<IndexedArtwork>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IndexedArtwork {
    src: Option<String>,
    data_url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IndexedTag {
    id: String,
    #[serde(default)]
    track_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IndexedPlaylist {
    id: String,
    #[serde(default)]
    track_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IndexedFolder {
    id: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    track_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SmartPlaylist {
    id: String,
    #[serde(rename = "match")]
    match_mode: String,
    #[serde(default)]
    rules: Vec<SmartPlaylistRule>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SmartPlaylistRule {
    #[serde(default)]
    field: String,
    #[serde(default)]
    operator: String,
    #[serde(default)]
    value: String,
    value2: Option<String>,
    /// Nested rule group (`match: "all" | "any"` + child `rules`).
    #[serde(rename = "match")]
    match_mode: Option<String>,
    #[serde(default)]
    rules: Option<Vec<SmartPlaylistRule>>,
}

struct TrackColumns {
    folder_id: String,
    path: String,
    file_name: String,
    title: String,
    artist: String,
    album: String,
    album_artist: String,
    artist_id: String,
    artist_display: String,
    album_id: String,
    album_display: String,
    genre: String,
    composer: String,
    disc: String,
    audio_format: String,
    year: Option<i64>,
    track_number: Option<i64>,
    disk_number: Option<i64>,
    bpm: Option<f64>,
    duration: f64,
    file_modified_at: Option<i64>,
    file_created_at: Option<i64>,
    artwork_src: String,
    search_text: String,
}

fn library_key(value: &str) -> String {
    let trimmed = value.trim().to_lowercase();
    if trimmed.is_empty() {
        "unknown".to_string()
    } else {
        trimmed
    }
}

fn opt_i64(value: Option<f64>) -> Option<i64> {
    value.filter(|v| v.is_finite()).map(|v| v as i64)
}

fn opt_f64(value: Option<f64>) -> Option<f64> {
    value.filter(|v| v.is_finite())
}

fn extract_track_columns(json: &str) -> TrackColumns {
    let fields: IndexedTrackFields = serde_json::from_str(json).unwrap_or_default();
    let album = fields.album.unwrap_or_default();
    let album_artist = fields.album_artist.unwrap_or_default();
    let genre = fields.genre.unwrap_or_default();
    let composer = fields.composer.unwrap_or_default();
    let audio_format = fields.audio_format.unwrap_or_default();
    let disk_number = opt_i64(fields.disk_number);
    let disc = fields
        .disc
        .filter(|d| !d.is_empty())
        .or_else(|| disk_number.filter(|n| *n != 0).map(|n| n.to_string()))
        .unwrap_or_default();

    let artist_display = if !album_artist.is_empty() {
        album_artist.clone()
    } else if !fields.artist.is_empty() {
        fields.artist.clone()
    } else {
        UNKNOWN_ARTIST.to_string()
    };
    let album_display = if !album.is_empty() {
        album.clone()
    } else {
        UNKNOWN_ALBUM.to_string()
    };
    let artist_id = library_key(&artist_display);
    let album_id = format!("{artist_id}::{}", library_key(&album_display));
    let artwork_src = fields
        .artwork
        .and_then(|a| a.src.or(a.data_url))
        .unwrap_or_default();
    let duration = if fields.duration.is_finite() && fields.duration > 0.0 {
        fields.duration
    } else {
        0.0
    };

    let search_text = [
        fields.title.as_str(),
        fields.artist.as_str(),
        album.as_str(),
        album_artist.as_str(),
        genre.as_str(),
        composer.as_str(),
        fields.file_name.as_str(),
        disc.as_str(),
    ]
    .join(" ")
    .to_lowercase();

    TrackColumns {
        folder_id: fields.folder_id,
        path: fields.path,
        file_name: fields.file_name,
        title: fields.title,
        artist: fields.artist,
        album,
        album_artist,
        artist_id,
        artist_display,
        album_id,
        album_display,
        genre,
        composer,
        disc,
        audio_format,
        year: opt_i64(fields.year),
        track_number: opt_i64(fields.track_number),
        disk_number,
        bpm: opt_f64(fields.bpm),
        duration,
        file_modified_at: opt_i64(fields.file_modified_at),
        file_created_at: fields.file_created_at,
        artwork_src,
        search_text,
    }
}

const TRACK_COLUMNS_DDL: &[(&str, &str)] = &[
    ("folder_id", "TEXT NOT NULL DEFAULT ''"),
    ("path", "TEXT NOT NULL DEFAULT ''"),
    ("file_name", "TEXT NOT NULL DEFAULT ''"),
    ("title", "TEXT NOT NULL DEFAULT ''"),
    ("artist", "TEXT NOT NULL DEFAULT ''"),
    ("album", "TEXT NOT NULL DEFAULT ''"),
    ("album_artist", "TEXT NOT NULL DEFAULT ''"),
    ("artist_id", "TEXT NOT NULL DEFAULT ''"),
    ("artist_display", "TEXT NOT NULL DEFAULT ''"),
    ("album_id", "TEXT NOT NULL DEFAULT ''"),
    ("album_display", "TEXT NOT NULL DEFAULT ''"),
    ("genre", "TEXT NOT NULL DEFAULT ''"),
    ("composer", "TEXT NOT NULL DEFAULT ''"),
    ("disc", "TEXT NOT NULL DEFAULT ''"),
    ("audio_format", "TEXT NOT NULL DEFAULT ''"),
    ("year", "INTEGER"),
    ("track_number", "INTEGER"),
    ("disk_number", "INTEGER"),
    ("bpm", "REAL"),
    ("duration", "REAL NOT NULL DEFAULT 0"),
    ("file_modified_at", "INTEGER"),
    ("file_created_at", "INTEGER"),
    ("artwork_src", "TEXT NOT NULL DEFAULT ''"),
    ("search_text", "TEXT NOT NULL DEFAULT ''"),
];

impl LibraryDb {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut connection = Connection::open(path)?;
        connection.create_scalar_function(
            "contains_exact",
            2,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| {
                let haystack = ctx.get::<String>(0)?;
                let needle = ctx.get::<String>(1)?;
                Ok(contains_exact_value(&haystack, &needle))
            },
        )?;
        connection.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -32000;
             PRAGMA mmap_size = 268435456;
             CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS tracks (
                 id TEXT PRIMARY KEY,
                 json TEXT NOT NULL,
                 folder_id TEXT NOT NULL DEFAULT '',
                 path TEXT NOT NULL DEFAULT '',
                 file_name TEXT NOT NULL DEFAULT '',
                 title TEXT NOT NULL DEFAULT '',
                 artist TEXT NOT NULL DEFAULT '',
                 album TEXT NOT NULL DEFAULT '',
                 album_artist TEXT NOT NULL DEFAULT '',
                 artist_id TEXT NOT NULL DEFAULT '',
                 artist_display TEXT NOT NULL DEFAULT '',
                 album_id TEXT NOT NULL DEFAULT '',
                 album_display TEXT NOT NULL DEFAULT '',
                 genre TEXT NOT NULL DEFAULT '',
                 composer TEXT NOT NULL DEFAULT '',
                 disc TEXT NOT NULL DEFAULT '',
                 audio_format TEXT NOT NULL DEFAULT '',
                 year INTEGER,
                 track_number INTEGER,
                 disk_number INTEGER,
                 bpm REAL,
                 duration REAL NOT NULL DEFAULT 0,
                 file_modified_at INTEGER,
                 file_created_at INTEGER,
                 artwork_src TEXT NOT NULL DEFAULT '',
                 search_text TEXT NOT NULL DEFAULT ''
             );
             CREATE TABLE IF NOT EXISTS state (key TEXT PRIMARY KEY, json TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS favorite_tracks (
                 position INTEGER NOT NULL,
                 track_id TEXT PRIMARY KEY
             );
             CREATE TABLE IF NOT EXISTS tag_tracks (
                 tag_id TEXT NOT NULL,
                 position INTEGER NOT NULL,
                 track_id TEXT NOT NULL,
                 PRIMARY KEY (tag_id, track_id)
             );
             CREATE TABLE IF NOT EXISTS playlist_tracks (
                 playlist_id TEXT NOT NULL,
                 position INTEGER NOT NULL,
                 track_id TEXT NOT NULL,
                 PRIMARY KEY (playlist_id, position)
             );
             CREATE TABLE IF NOT EXISTS folder_tracks (
                 folder_id TEXT NOT NULL,
                 position INTEGER NOT NULL,
                 track_id TEXT NOT NULL,
                 PRIMARY KEY (folder_id, position)
             );
             CREATE TABLE IF NOT EXISTS folder_roots (
                 folder_id TEXT PRIMARY KEY,
                 path TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS track_keys (
                 track_id TEXT PRIMARY KEY,
                 key_label TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS play_history (
                 track_id TEXT PRIMARY KEY,
                 played_at INTEGER NOT NULL,
                 play_count INTEGER NOT NULL DEFAULT 1
             );
             CREATE INDEX IF NOT EXISTS idx_play_history_played_at
                 ON play_history(played_at DESC);",
        )?;
        ensure_track_columns(&connection)?;
        create_indexes(&connection)?;
        migrate_if_needed(&mut connection)?;
        ensure_fts(&connection)?;
        Ok(Self { connection })
    }

    /// True once a full library has been written (after migration from `library.json`).
    pub fn is_initialized(&self) -> Result<bool> {
        let value: Option<String> = self
            .connection
            .query_row("SELECT value FROM meta WHERE key = 'schema'", [], |row| row.get(0))
            .optional()?;
        Ok(value.is_some())
    }

    /// Native installs can save individual rows without ever writing a full replacement.
    /// A missing schema marker alone is therefore insufficient for a legacy import.
    pub fn can_import_legacy_library(&self) -> Result<bool> {
        Ok(self.connection.query_row(
            "SELECT NOT EXISTS (SELECT 1 FROM meta WHERE key = 'schema')
                AND NOT EXISTS (SELECT 1 FROM tracks)
                AND NOT EXISTS (SELECT 1 FROM state)",
            [],
            |row| row.get(0),
        )?)
    }

    pub fn track_count(&self) -> Result<u64> {
        Ok(self
            .connection
            .query_row("SELECT COUNT(*) FROM tracks", [], |row| row.get::<_, i64>(0))?
            as u64)
    }

    /// Returns the stored state as one JSON object (`tracks` keeps insertion order).
    pub fn load_json(&self) -> Result<String> {
        let mut json = String::with_capacity(1 << 20);
        json.push_str("{\"tracks\":{");
        let mut statement = self
            .connection
            .prepare("SELECT id, json FROM tracks ORDER BY rowid")?;
        let mut rows = statement.query([])?;
        let mut first = true;
        while let Some(row) = rows.next()? {
            if !first {
                json.push(',');
            }
            first = false;
            let id: String = row.get(0)?;
            push_json_string(&mut json, &id);
            json.push(':');
            json.push_str(row.get_ref(1)?.as_str().map_err(rusqlite::Error::from)?);
        }
        json.push('}');
        let mut statement = self
            .connection
            .prepare("SELECT key, json FROM state ORDER BY key")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let key: String = row.get(0)?;
            if key == "tracks" {
                continue;
            }
            json.push(',');
            push_json_string(&mut json, &key);
            json.push(':');
            json.push_str(row.get_ref(1)?.as_str().map_err(rusqlite::Error::from)?);
        }
        json.push('}');
        Ok(json)
    }

    /// Returns only the non-track `LibraryState` keys (`tracks` is `{}`), so startup at 100k+
    /// tracks transfers kilobytes instead of tens of megabytes.
    pub fn load_shell_json(&self) -> Result<String> {
        let mut json = String::with_capacity(16 * 1024);
        json.push_str("{\"tracks\":{}");
        let mut statement = self
            .connection
            .prepare("SELECT key, json FROM state ORDER BY key")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let key: String = row.get(0)?;
            if key == "tracks" {
                continue;
            }
            json.push(',');
            push_json_string(&mut json, &key);
            json.push(':');
            json.push_str(row.get_ref(1)?.as_str().map_err(rusqlite::Error::from)?);
        }
        json.push('}');
        Ok(json)
    }

    pub fn has_state(&self, key: &str) -> Result<bool> {
        self.connection
            .prepare_cached("SELECT 1 FROM state WHERE key = ?1")?
            .exists([key])
            .map_err(Into::into)
    }

    pub fn apply(&mut self, patch: &LibraryPatch) -> Result<()> {
        let bulk_fts_rebuild = patch.replace_tracks && patch.upserts.len() > 1_000;
        let transaction = self.connection.transaction()?;
        if bulk_fts_rebuild {
            transaction.execute_batch(
                "DROP TRIGGER IF EXISTS tracks_fts_ai;
                 DROP TRIGGER IF EXISTS tracks_fts_ad;
                 DROP TRIGGER IF EXISTS tracks_fts_au;",
            )?;
        }
        if patch.replace_tracks {
            transaction.execute("DELETE FROM tracks", [])?;
        }
        {
            let mut upsert = transaction.prepare_cached(
                "INSERT INTO tracks (
                    id, json, folder_id, path, file_name, title, artist, album, album_artist,
                    artist_id, artist_display, album_id, album_display, genre, composer, disc,
                    audio_format, year, track_number, disk_number, bpm, duration,
                    file_modified_at, file_created_at, artwork_src, search_text
                 ) VALUES (
                    ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9,
                    ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                    ?17, ?18, ?19, ?20, ?21, ?22,
                    ?23, ?24, ?25, ?26
                 )
                 ON CONFLICT(id) DO UPDATE SET
                    json = excluded.json,
                    folder_id = excluded.folder_id,
                    path = excluded.path,
                    file_name = excluded.file_name,
                    title = excluded.title,
                    artist = excluded.artist,
                    album = excluded.album,
                    album_artist = excluded.album_artist,
                    artist_id = excluded.artist_id,
                    artist_display = excluded.artist_display,
                    album_id = excluded.album_id,
                    album_display = excluded.album_display,
                    genre = excluded.genre,
                    composer = excluded.composer,
                    disc = excluded.disc,
                    audio_format = excluded.audio_format,
                    year = excluded.year,
                    track_number = excluded.track_number,
                    disk_number = excluded.disk_number,
                    bpm = excluded.bpm,
                    duration = excluded.duration,
                    file_modified_at = excluded.file_modified_at,
                    file_created_at = excluded.file_created_at,
                    artwork_src = excluded.artwork_src,
                    search_text = excluded.search_text",
            )?;
            for (id, json) in &patch.upserts {
                let c = extract_track_columns(json);
                upsert.execute(params![
                    id,
                    json,
                    c.folder_id,
                    c.path,
                    c.file_name,
                    c.title,
                    c.artist,
                    c.album,
                    c.album_artist,
                    c.artist_id,
                    c.artist_display,
                    c.album_id,
                    c.album_display,
                    c.genre,
                    c.composer,
                    c.disc,
                    c.audio_format,
                    c.year,
                    c.track_number,
                    c.disk_number,
                    c.bpm,
                    c.duration,
                    c.file_modified_at,
                    c.file_created_at,
                    c.artwork_src,
                    c.search_text,
                ])?;
            }
            let mut delete = transaction.prepare_cached("DELETE FROM tracks WHERE id = ?1")?;
            let mut delete_history =
                transaction.prepare_cached("DELETE FROM play_history WHERE track_id = ?1")?;
            for id in &patch.deletes {
                delete.execute(params![id])?;
                delete_history.execute(params![id])?;
            }
            let mut read_state =
                transaction.prepare_cached("SELECT json FROM state WHERE key = ?1")?;
            let mut state = transaction.prepare_cached(
                "INSERT INTO state (key, json) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET json = excluded.json",
            )?;
            for (key, json) in &patch.state {
                if key == "tracks" {
                    continue;
                }
                let unchanged = read_state
                    .query_row(params![key], |row| {
                        Ok(row.get_ref(0)?.as_str().ok() == Some(json.as_str()))
                    })
                    .optional()?
                    .unwrap_or(false);
                if unchanged && !patch.replace_tracks {
                    continue;
                }
                state.execute(params![key, json])?;
                sync_state_index(&transaction, key, json)?;
            }
        }
        if bulk_fts_rebuild {
            transaction.execute_batch(
                "INSERT INTO tracks_fts(tracks_fts) VALUES ('rebuild');
                 CREATE TRIGGER IF NOT EXISTS tracks_fts_ai AFTER INSERT ON tracks BEGIN
                     INSERT INTO tracks_fts(rowid, search_text) VALUES (new.rowid, new.search_text);
                 END;
                 CREATE TRIGGER IF NOT EXISTS tracks_fts_ad AFTER DELETE ON tracks BEGIN
                     INSERT INTO tracks_fts(tracks_fts, rowid, search_text) VALUES ('delete', old.rowid, old.search_text);
                 END;
                 CREATE TRIGGER IF NOT EXISTS tracks_fts_au AFTER UPDATE OF search_text ON tracks BEGIN
                     INSERT INTO tracks_fts(tracks_fts, rowid, search_text) VALUES ('delete', old.rowid, old.search_text);
                     INSERT INTO tracks_fts(rowid, search_text) VALUES (new.rowid, new.search_text);
                 END;",
            )?;
        }
        if patch.replace_tracks {
            transaction.execute(
                "INSERT INTO meta (key, value) VALUES ('schema', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![SCHEMA_VERSION],
            )?;
        }
        let summary_dirty = patch.replace_tracks
            || !patch.upserts.is_empty()
            || !patch.deletes.is_empty()
            || patch.state.iter().any(|(k, _)| k == "favoriteTrackIds");
        if summary_dirty {
            transaction.execute("DELETE FROM meta WHERE key = 'summary'", [])?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Writes a consistent copy of the database to `path` (for backups).
    pub fn backup_to(&self, path: &Path) -> Result<()> {
        let _ = std::fs::remove_file(path);
        self.connection
            .execute("VACUUM INTO ?1", params![path.to_string_lossy()])?;
        Ok(())
    }

    /// Caps this connection's page cache at `kib` KiB (`PRAGMA cache_size`). `open` sets 32 MB,
    /// which suits one long-lived connection; callers with several can keep less each.
    pub fn set_cache_size_kib(&self, kib: u32) -> Result<()> {
        self.connection
            .execute_batch(&format!("PRAGMA cache_size = -{kib};"))?;
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // Indexed queries (for paged / 100k+ track UIs)
    // -----------------------------------------------------------------------------------------

    /// Queries a page of tracks for any Playhead source, with optional search, sorting and paging.
    pub fn query_tracks(&self, query: &TrackQuery) -> Result<TrackPage> {
        let Some(built) = self.build_track_query(query)? else {
            return Ok(TrackPage::default());
        };
        let (total, total_duration) = if query.skip_count.unwrap_or(false) {
            (0i64, 0.0f64)
        } else if query.source_type == "library-tracks"
            && search_tokens(query.search.as_deref()).is_empty()
        {
            // Fast path: reuse the cached O(1) library summary instead of scanning 100k rows.
            let summary = self.library_summary()?;
            (summary.track_count as i64, summary.total_duration)
        } else {
            let count_sql = format!(
                "SELECT COUNT(*), COALESCE(SUM(t.duration), 0.0) {} {}",
                built.from_clause, built.where_clause
            );
            self.connection.query_row(
                &count_sql,
                params_from_iter(built.params.iter()),
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?
        };
        let offset = query.offset.unwrap_or(0) as i64;
        let limit = query.limit.unwrap_or(200).min(100_000) as i64;
        let mut page_params = built.params;
        page_params.push(SqlValue::Integer(limit));
        page_params.push(SqlValue::Integer(offset));
        let page_sql = format!(
            "SELECT t.json {} {} {} LIMIT ?{} OFFSET ?{}",
            built.from_clause,
            built.where_clause,
            built.order_clause,
            page_params.len() - 1,
            page_params.len()
        );
        let mut stmt = self.connection.prepare_cached(&page_sql)?;
        let rows = stmt.query_map(params_from_iter(page_params.iter()), |row| {
            row.get::<_, String>(0)
        })?;
        let mut tracks = Vec::new();
        for row in rows {
            tracks.push(row?);
        }
        Ok(TrackPage {
            total: total.max(0) as u64,
            total_duration,
            tracks,
        })
    }

    /// Returns every matching track id in query order (for play-all / queue / shuffle).
    pub fn query_track_ids(&self, query: &TrackQuery) -> Result<Vec<String>> {
        let Some(built) = self.build_track_query(query)? else {
            return Ok(Vec::new());
        };
        let sql = format!(
            "SELECT t.id {} {} {}",
            built.from_clause, built.where_clause, built.order_clause
        );
        let mut stmt = self.connection.prepare_cached(&sql)?;
        let rows = stmt.query_map(params_from_iter(built.params.iter()), |row| {
            row.get::<_, String>(0)
        })?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row?);
        }
        Ok(ids)
    }

    /// Fetches full track JSON objects for the given ids, preserving the requested order.
    pub fn get_tracks_by_ids(&self, ids: &[String]) -> Result<Vec<String>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut by_id: HashMap<String, String> = HashMap::with_capacity(ids.len());
        // Query in chunks under SQLite's bind parameter limit.
        for chunk in ids.chunks(500) {
            let placeholders: Vec<String> = (1..=chunk.len()).map(|i| format!("?{i}")).collect();
            let sql = format!(
                "SELECT id, json FROM tracks WHERE id IN ({})",
                placeholders.join(",")
            );
            let mut stmt = self.connection.prepare(&sql)?;
            let rows = stmt.query_map(
                params_from_iter(chunk.iter().map(|s| SqlValue::Text(s.clone()))),
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )?;
            for row in rows {
                let (id, json) = row?;
                by_id.insert(id, json);
            }
        }
        Ok(ids.iter().filter_map(|id| by_id.get(id).cloned()).collect())
    }

    /// Finds a single track JSON by its filesystem path (exact indexed lookup first, falling back
    /// to case-insensitive match on Windows/macOS where drive letters or casing can differ).
    pub fn get_track_by_path(&self, path: &str) -> Result<Option<String>> {
        let exact: Option<String> = self
            .connection
            .query_row(
                "SELECT json FROM tracks WHERE path = ?1 LIMIT 1",
                params![path],
                |row| row.get(0),
            )
            .optional()?;
        if exact.is_some() {
            return Ok(exact);
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            let folded: Option<String> = self
                .connection
                .query_row(
                    "SELECT json FROM tracks WHERE path = ?1 COLLATE NOCASE LIMIT 1",
                    params![path],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(folded)
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        Ok(None)
    }

    /// `(id, artist, album)` for each id that exists, read from the indexed columns rather than
    /// the stored JSON, for shuffling large queues.
    pub fn get_artist_album_by_ids(
        &self,
        ids: &[String],
    ) -> Result<Vec<(String, String, String)>> {
        let mut found = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(500) {
            let placeholders: Vec<String> = (1..=chunk.len()).map(|i| format!("?{i}")).collect();
            let sql = format!(
                "SELECT id, artist, album FROM tracks WHERE id IN ({})",
                placeholders.join(",")
            );
            let mut stmt = self.connection.prepare(&sql)?;
            let rows = stmt.query_map(
                params_from_iter(chunk.iter().map(|s| SqlValue::Text(s.clone()))),
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            for row in rows {
                found.push(row?);
            }
        }
        Ok(found)
    }

    /// Lists artists grouped directly by SQLite, sorted alphabetically, with optional search + paging.
    pub fn list_artists(
        &self,
        search: Option<&str>,
        offset: u64,
        limit: u64,
    ) -> Result<ArtistPage> {
        let tokens = search_tokens(search);
        let mut params_vec: Vec<SqlValue> = Vec::new();
        let mut conditions = Vec::new();
        for token in &tokens {
            params_vec.push(SqlValue::Text(token.clone()));
            conditions.push(format!("instr(lower(artist_display), ?{}) > 0", params_vec.len()));
        }
        let where_sql = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conditions.join(" AND "))
        };
        let count_sql = format!("SELECT COUNT(DISTINCT artist_id) FROM tracks {where_sql}");
        let total: i64 = self.connection.query_row(
            &count_sql,
            params_from_iter(params_vec.iter()),
            |row| row.get(0),
        )?;
        let limit = limit.min(50_000) as i64;
        params_vec.push(SqlValue::Integer(limit));
        params_vec.push(SqlValue::Integer(offset as i64));
        let sql = format!(
            "SELECT artist_id, MIN(artist_display), COUNT(*),
                    GROUP_CONCAT(DISTINCT CASE WHEN artwork_src != '' THEN artwork_src ELSE NULL END)
             FROM tracks
             {where_sql}
             GROUP BY artist_id
             ORDER BY MIN(artist_display) COLLATE NOCASE ASC, artist_id ASC
             LIMIT ?{} OFFSET ?{}",
            params_vec.len() - 1,
            params_vec.len()
        );
        let mut stmt = self.connection.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(params_vec.iter()), |row| {
            let raw_art: Option<String> = row.get(3)?;
            let artwork_srcs: Vec<String> = raw_art
                .unwrap_or_default()
                .split(',')
                .filter(|s| !s.is_empty())
                .take(4)
                .map(str::to_string)
                .collect();
            let artwork_src = artwork_srcs.first().cloned();
            Ok(ArtistSummary {
                id: row.get(0)?,
                name: row.get(1)?,
                track_count: row.get::<_, i64>(2)?.max(0) as u64,
                artwork_src,
                artwork_srcs,
            })
        })?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(ArtistPage {
            total: total.max(0) as u64,
            items,
        })
    }

    /// Lists albums grouped directly by SQLite, sorted alphabetically, with optional search + paging.
    pub fn list_albums(
        &self,
        search: Option<&str>,
        offset: u64,
        limit: u64,
    ) -> Result<AlbumPage> {
        let tokens = search_tokens(search);
        let mut params_vec: Vec<SqlValue> = Vec::new();
        let mut conditions = Vec::new();
        for token in &tokens {
            params_vec.push(SqlValue::Text(token.clone()));
            let idx = params_vec.len();
            conditions.push(format!(
                "(instr(lower(album_display), ?{idx}) > 0 OR instr(lower(artist_display), ?{idx}) > 0)"
            ));
        }
        let where_sql = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conditions.join(" AND "))
        };
        let count_sql = format!("SELECT COUNT(DISTINCT album_id) FROM tracks {where_sql}");
        let total: i64 = self.connection.query_row(
            &count_sql,
            params_from_iter(params_vec.iter()),
            |row| row.get(0),
        )?;
        let limit = limit.min(50_000) as i64;
        params_vec.push(SqlValue::Integer(limit));
        params_vec.push(SqlValue::Integer(offset as i64));
        let sql = format!(
            "SELECT album_id, MIN(album_display), MIN(artist_display), MIN(year), COUNT(*),
                    MAX(CASE WHEN artwork_src != '' THEN artwork_src ELSE NULL END)
             FROM tracks
             {where_sql}
             GROUP BY album_id
             ORDER BY MIN(album_display) COLLATE NOCASE ASC, album_id ASC
             LIMIT ?{} OFFSET ?{}",
            params_vec.len() - 1,
            params_vec.len()
        );
        let mut stmt = self.connection.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(params_vec.iter()), |row| {
            Ok(AlbumSummary {
                id: row.get(0)?,
                title: row.get(1)?,
                artist: row.get(2)?,
                year: row.get(3)?,
                track_count: row.get::<_, i64>(4)?.max(0) as u64,
                artwork_src: row.get(5)?,
            })
        })?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(AlbumPage {
            total: total.max(0) as u64,
            items,
        })
    }

    pub fn library_summary(&self) -> Result<LibrarySummary> {
        if let Some(cached) = self
            .connection
            .query_row("SELECT value FROM meta WHERE key = 'summary'", [], |row| {
                row.get::<_, String>(0)
            })
            .optional()?
        {
            if let Ok(summary) = serde_json::from_str::<LibrarySummary>(&cached) {
                return Ok(summary);
            }
        }
        let (track_count, artist_count, album_count, total_duration): (i64, i64, i64, f64) =
            self.connection.query_row(
                "SELECT COUNT(*), COUNT(DISTINCT artist_id), COUNT(DISTINCT album_id),
                        COALESCE(SUM(duration), 0.0)
                 FROM tracks",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?;
        let favorite_count: i64 = self.connection.query_row(
            "SELECT COUNT(*) FROM favorite_tracks f JOIN tracks t ON t.id = f.track_id",
            [],
            |row| row.get(0),
        )?;
        let recently_played_count: i64 = self.connection.query_row(
            "SELECT COUNT(*) FROM play_history ph JOIN tracks t ON t.id = ph.track_id",
            [],
            |row| row.get(0),
        )?;
        let summary = LibrarySummary {
            track_count: track_count.max(0) as u64,
            artist_count: artist_count.max(0) as u64,
            album_count: album_count.max(0) as u64,
            favorite_count: favorite_count.max(0) as u64,
            recently_played_count: recently_played_count.max(0) as u64,
            total_duration,
        };
        if let Ok(json) = serde_json::to_string(&summary) {
            let _ = self.connection.execute(
                "INSERT INTO meta (key, value) VALUES ('summary', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![json],
            );
        }
        Ok(summary)
    }

    /// Records a playback event for `track_id`, updating its `played_at` timestamp and
    /// incrementing `play_count`. Caps history to the 500 most recently played tracks.
    pub fn record_play(&self, track_id: &str, played_at_ms: i64) -> Result<()> {
        let tx = self.connection.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO play_history (track_id, played_at, play_count)
             VALUES (?1, ?2, 1)
             ON CONFLICT(track_id) DO UPDATE SET
                 played_at = excluded.played_at,
                 play_count = play_count + 1",
            params![track_id, played_at_ms],
        )?;
        tx.execute(
            "DELETE FROM play_history
             WHERE track_id NOT IN (
                 SELECT track_id FROM play_history ORDER BY played_at DESC LIMIT 500
             )",
            [],
        )?;
        tx.execute("DELETE FROM meta WHERE key = 'summary'", [])?;
        tx.commit()?;
        Ok(())
    }

    /// Forgets every play: Recently Played empties. Play counts go with it.
    pub fn clear_play_history(&self) -> Result<()> {
        let tx = self.connection.unchecked_transaction()?;
        tx.execute("DELETE FROM play_history", [])?;
        tx.execute("DELETE FROM meta WHERE key = 'summary'", [])?;
        tx.commit()?;
        Ok(())
    }

    /// Returns `(id, path)` for every track stored in SQLite (fast scan for missing-file checks).
    pub fn all_track_paths(&self) -> Result<Vec<(String, String)>> {
        let mut stmt = self
            .connection
            .prepare("SELECT id, path FROM tracks ORDER BY title COLLATE NOCASE ASC")?;
        let mut rows = stmt.query([])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            out.push((row.get::<_, String>(0)?, row.get::<_, String>(1)?));
        }
        Ok(out)
    }

    /// Returns folder ids that still contain hidden dotfile (e.g. macOS AppleDouble `._*`) or
    /// `__MACOSX` tracks scanned by an older version, so launch can rescan and prune them.
    pub fn hidden_track_folder_ids(&self) -> Result<Vec<String>> {
        let mut stmt = self.connection.prepare(
            "SELECT DISTINCT folder_id FROM tracks
             WHERE folder_id != ''
               AND (file_name LIKE '.%' OR path LIKE '%/__MACOSX/%' OR path LIKE '%\\__MACOSX\\%')",
        )?;
        let mut rows = stmt.query([])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            out.push(row.get::<_, String>(0)?);
        }
        Ok(out)
    }

    /// Relinks an existing track to a new file path in place, preserving its `id` so playlists,
    /// tags, favorites, hot cues, and play history remain intact.
    pub fn relink_track_path(&self, track_id: &str, new_path: &str) -> Result<bool> {
        let Some(raw_json) = self
            .connection
            .query_row("SELECT json FROM tracks WHERE id = ?1", params![track_id], |row| {
                row.get::<_, String>(0)
            })
            .optional()?
        else {
            return Ok(false);
        };
        let mut value: serde_json::Value = serde_json::from_str(&raw_json)
            .map_err(|error| crate::error::CoreError::Other(error.to_string()))?;
        let Some(obj) = value.as_object_mut() else {
            return Ok(false);
        };
        obj.insert("path".into(), serde_json::Value::String(new_path.to_string()));
        if let Some(name) = Path::new(new_path).file_name().and_then(|n| n.to_str()) {
            obj.insert("fileName".into(), serde_json::Value::String(name.to_string()));
        }
        obj.remove("fileCreatedAt");
        if let Ok(meta) = std::fs::metadata(new_path) {
            if let Some(created) = crate::scan::file_created_ms(&meta) {
                obj.insert("fileCreatedAt".into(), created.into());
            }
            obj.insert("fileSize".into(), serde_json::json!(meta.len()));
            if let Ok(modified) = meta.modified() {
                if let Ok(dur) = modified.duration_since(std::time::UNIX_EPOCH) {
                    obj.insert("fileModifiedAt".into(), serde_json::json!(dur.as_millis() as i64));
                }
            }
        }
        let updated_json = serde_json::to_string(&value)
            .map_err(|error| crate::error::CoreError::Other(error.to_string()))?;
        let cols = extract_track_columns(&updated_json);
        let tx = self.connection.unchecked_transaction()?;
        tx.execute(
            "UPDATE tracks SET
                 json = ?2,
                 path = ?3,
                 file_name = ?4,
                 file_modified_at = ?5,
                 search_text = ?6,
                 file_created_at = ?7
             WHERE id = ?1",
            params![
                track_id,
                updated_json,
                cols.path,
                cols.file_name,
                cols.file_modified_at,
                cols.search_text,
                cols.file_created_at,
            ],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Returns the 0-based index of `track_id` inside `query`, or `None` if absent.
    pub fn query_track_index(&self, query: &TrackQuery, track_id: &str) -> Result<Option<u64>> {
        let Some(built) = self.build_track_query(query)? else {
            return Ok(None);
        };
        let sql = format!(
            "SELECT t.id {} {} {}",
            built.from_clause, built.where_clause, built.order_clause
        );
        let mut stmt = self.connection.prepare(&sql)?;
        let mut rows = stmt.query(params_from_iter(built.params.iter()))?;
        let mut index = 0u64;
        while let Some(row) = rows.next()? {
            let id = row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?;
            if id == track_id {
                return Ok(Some(index));
            }
            index += 1;
        }
        Ok(None)
    }

    /// Counts how many tracks match an unsaved smart-playlist draft (for live preview).
    pub fn count_smart_playlist_draft(
        &self,
        match_mode: &str,
        rules_json: &str,
        now_ms: Option<i64>,
    ) -> Result<u64> {
        let rules: Vec<SmartPlaylistRule> = serde_json::from_str(rules_json).unwrap_or_default();
        if rules.is_empty() {
            return Ok(0);
        }
        let now_ms = now_ms.unwrap_or_else(current_epoch_ms);
        let mut params_vec: Vec<SqlValue> = Vec::new();
        let mut rule_sqls = Vec::with_capacity(rules.len());
        for rule in &rules {
            rule_sqls.push(smart_rule_sql(rule, now_ms, &mut params_vec));
        }
        let joiner = if match_mode == "any" { " OR " } else { " AND " };
        let sql = format!("SELECT COUNT(*) FROM tracks t WHERE ({})", rule_sqls.join(joiner));
        let count: i64 = self.connection.query_row(
            &sql,
            params_from_iter(params_vec.iter()),
            |row| row.get(0),
        )?;
        Ok(count.max(0) as u64)
    }

    /// Builds `FolderTreeNode` JSON for every library folder directly from SQLite paths.
    pub fn get_folder_trees_json(&self) -> Result<String> {
        let folders_json: Option<String> = self
            .connection
            .query_row("SELECT json FROM state WHERE key = 'folders'", [], |row| {
                row.get(0)
            })
            .optional()?;
        let Some(folders_json) = folders_json else {
            return Ok("[]".to_string());
        };
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct FolderHeader {
            id: String,
            name: String,
            path: String,
        }
        let folders: Vec<FolderHeader> = serde_json::from_str(&folders_json).unwrap_or_default();
        let mut trees: Vec<FolderTreeNodeOut> = Vec::with_capacity(folders.len());
        let mut stmt = self.connection.prepare_cached(
            "SELECT t.path FROM folder_tracks ft JOIN tracks t ON t.id = ft.track_id WHERE ft.folder_id = ?1",
        )?;
        for folder in folders {
            let base = folder.path.trim_end_matches(['/', '\\']);
            let mut builder = FolderNodeBuilder::new(folder.path.clone(), folder.name);
            let mut rows = stmt.query(params![folder.id])?;
            while let Some(row) = rows.next()? {
                let track_path = row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?;
                if !track_path.starts_with(base) {
                    continue;
                }
                let rest = &track_path[base.len()..];
                let Some(sep) = rest.chars().next().filter(|c| *c == '/' || *c == '\\') else {
                    continue;
                };
                let after_sep = &rest[sep.len_utf8()..];
                if after_sep.is_empty() {
                    continue;
                }
                builder.insert(after_sep, sep);
            }
            trees.push(builder.into_sorted_out());
        }
        Ok(serde_json::to_string(&trees).unwrap_or_else(|_| "[]".to_string()))
    }

    /// Runs of local tracks with the same normalized artist and title and durations within
    /// 3 s, by id, each with its first title in lower case.
    fn duplicate_id_groups(&self) -> Result<Vec<(String, Vec<String>)>> {
        let mut stmt = self.connection.prepare_cached(
            "SELECT id, title, artist, duration, path FROM tracks WHERE title != ''",
        )?;
        let mut by_name: HashMap<String, Vec<(f64, String, String)>> = HashMap::new();
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let path = row.get_ref(4)?.as_str().map_err(rusqlite::Error::from)?;
            if path.starts_with("soundcloud:") {
                continue;
            }
            let title = row.get_ref(1)?.as_str().map_err(rusqlite::Error::from)?;
            let norm_title = normalize_dup_text(title);
            if norm_title.is_empty() {
                continue;
            }
            let artist = row.get_ref(2)?.as_str().map_err(rusqlite::Error::from)?;
            let key = format!("{}|{norm_title}", normalize_dup_text(artist));
            let id: String = row.get(0)?;
            let duration: f64 = row.get(3)?;
            by_name
                .entry(key)
                .or_default()
                .push((duration, title.to_string(), id));
        }

        // First collect only candidate duplicate runs by ID so we never load JSON for singletons.
        let mut id_groups: Vec<(String, Vec<String>)> = Vec::new();
        for mut candidates in by_name.into_values() {
            if candidates.len() < 2 {
                continue;
            }
            candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut run = vec![candidates[0].clone()];
            for item in candidates.into_iter().skip(1) {
                if (item.0 - run.last().unwrap().0).abs() <= 3.0 {
                    run.push(item);
                } else {
                    if run.len() > 1 {
                        let first_title = run[0].1.to_lowercase();
                        let ids: Vec<String> = run.into_iter().map(|r| r.2).collect();
                        id_groups.push((first_title, ids));
                    }
                    run = vec![item];
                }
            }
            if run.len() > 1 {
                let first_title = run[0].1.to_lowercase();
                let ids: Vec<String> = run.into_iter().map(|r| r.2).collect();
                id_groups.push((first_title, ids));
            }
        }
        Ok(id_groups)
    }

    /// How many sets of duplicates `find_duplicate_groups` would find, without loading any
    /// track. (It may find a few fewer: it also drops SoundCloud tracks by their JSON.)
    pub fn count_duplicate_groups(&self) -> Result<usize> {
        Ok(self.duplicate_id_groups()?.len())
    }

    /// Finds duplicate local tracks (matching `duplicates.ts`: normalized artist+title and
    /// duration within 3 s). Returns groups of raw track JSON strings, largest groups first.
    pub fn find_duplicate_groups(&self) -> Result<Vec<Vec<String>>> {
        let id_groups = self.duplicate_id_groups()?;
        let needed_ids: Vec<String> = id_groups
            .iter()
            .flat_map(|(_, ids)| ids.iter().cloned())
            .collect();
        if id_groups.is_empty() {
            return Ok(Vec::new());
        }

        // Fetch raw JSON only for candidate duplicate tracks.
        let mut json_by_id: HashMap<String, String> = HashMap::with_capacity(needed_ids.len());
        for chunk in needed_ids.chunks(500) {
            let placeholders: Vec<String> = (1..=chunk.len()).map(|i| format!("?{i}")).collect();
            let sql = format!(
                "SELECT id, json FROM tracks WHERE id IN ({})",
                placeholders.join(",")
            );
            let mut json_stmt = self.connection.prepare(&sql)?;
            let json_rows = json_stmt.query_map(
                params_from_iter(chunk.iter().map(|s| SqlValue::Text(s.clone()))),
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )?;
            for row in json_rows {
                let (id, json) = row?;
                if json.contains("\"soundcloud\"") {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) {
                        if v.get("soundcloud").is_some_and(|s| !s.is_null())
                            || v.get("source").and_then(|s| s.as_str()) == Some("soundcloud")
                        {
                            continue;
                        }
                    }
                }
                json_by_id.insert(id, json);
            }
        }

        let mut groups: Vec<(String, Vec<String>)> = Vec::with_capacity(id_groups.len());
        for (first_title, ids) in id_groups {
            let jsons: Vec<String> = ids
                .into_iter()
                .filter_map(|id| json_by_id.get(&id).cloned())
                .collect();
            if jsons.len() > 1 {
                groups.push((first_title, jsons));
            }
        }
        groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
        Ok(groups.into_iter().map(|(_, g)| g).collect())
    }

    fn load_smart_playlist(&self, id: &str) -> Result<Option<SmartPlaylist>> {
        let json: Option<String> = self
            .connection
            .query_row(
                "SELECT json FROM state WHERE key = 'smartPlaylists'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let Some(json) = json else {
            return Ok(None);
        };
        let playlists: Vec<SmartPlaylist> = serde_json::from_str(&json).unwrap_or_default();
        Ok(playlists.into_iter().find(|p| p.id == id))
    }

    fn build_track_query(&self, query: &TrackQuery) -> Result<Option<BuiltQuery>> {
        let mut params_vec: Vec<SqlValue> = Vec::new();
        let mut conditions: Vec<String> = Vec::new();
        let has_key_filter = query
            .match_keys
            .as_ref()
            .is_some_and(|keys| !keys.is_empty());
        let needs_key_join = query.sort_column.as_deref() == Some("key") || has_key_filter;
        let key_join = if needs_key_join {
            " LEFT JOIN track_keys tk ON tk.track_id = t.id"
        } else {
            ""
        };

        let (from_clause, default_order) = match query.source_type.as_str() {
            "library-tracks" => (
                format!("FROM tracks t{key_join}"),
                "t.title COLLATE NOCASE ASC, t.rowid ASC".to_string(),
            ),
            "library-artist" => {
                let Some(id) = query.source_id.as_ref() else {
                    return Ok(None);
                };
                params_vec.push(SqlValue::Text(id.clone()));
                conditions.push(format!("t.artist_id = ?{}", params_vec.len()));
                (
                    format!("FROM tracks t{key_join}"),
                    "t.title COLLATE NOCASE ASC, t.rowid ASC".to_string(),
                )
            }
            "library-album" => {
                let Some(id) = query.source_id.as_ref() else {
                    return Ok(None);
                };
                params_vec.push(SqlValue::Text(id.clone()));
                conditions.push(format!("t.album_id = ?{}", params_vec.len()));
                (
                    format!("FROM tracks t{key_join}"),
                    "COALESCE(t.disk_number, 0) ASC, COALESCE(t.track_number, 0) ASC, t.title COLLATE NOCASE ASC, t.rowid ASC"
                        .to_string(),
                )
            }
            "loved" => (
                format!("FROM favorite_tracks ft JOIN tracks t ON t.id = ft.track_id{key_join}"),
                "ft.position ASC".to_string(),
            ),
            "recently-played" => (
                format!("FROM play_history ph JOIN tracks t ON t.id = ph.track_id{key_join}"),
                "ph.played_at DESC".to_string(),
            ),
            "tag" => {
                let Some(id) = query.source_id.as_ref() else {
                    return Ok(None);
                };
                params_vec.push(SqlValue::Text(id.clone()));
                conditions.push(format!("tt.tag_id = ?{}", params_vec.len()));
                (
                    format!("FROM tag_tracks tt JOIN tracks t ON t.id = tt.track_id{key_join}"),
                    "tt.position ASC".to_string(),
                )
            }
            "playlist" => {
                let Some(id) = query.source_id.as_ref() else {
                    return Ok(None);
                };
                params_vec.push(SqlValue::Text(id.clone()));
                conditions.push(format!("pt.playlist_id = ?{}", params_vec.len()));
                (
                    format!("FROM playlist_tracks pt JOIN tracks t ON t.id = pt.track_id{key_join}"),
                    "pt.position ASC".to_string(),
                )
            }
            "folder" => {
                let Some(id) = query.source_id.as_ref() else {
                    return Ok(None);
                };
                params_vec.push(SqlValue::Text(id.clone()));
                conditions.push(format!("ft.folder_id = ?{}", params_vec.len()));
                let mut has_subfolder = false;
                if let Some(subfolder) = query.subfolder_path.as_deref() {
                    let base = subfolder.trim_end_matches(['/', '\\']);
                    if !base.is_empty() {
                        has_subfolder = true;
                        let include_sub = query.include_subfolders.unwrap_or(true);
                        // Use B-tree index range bounds on `idx_tracks_path`:
                        // `'/' + 1 == '0'` (0x2F -> 0x30), `'\\' + 1 == ']'` (0x5C -> 0x5D).
                        let sep = if base.contains('\\') && !base.contains('/') {
                            '\\'
                        } else {
                            '/'
                        };
                        let next_char = if sep == '\\' { ']' } else { '0' };
                        let lo = format!("{base}{sep}");
                        let hi = format!("{base}{next_char}");
                        params_vec.push(SqlValue::Text(lo));
                        let lo_idx = params_vec.len();
                        params_vec.push(SqlValue::Text(hi));
                        let hi_idx = params_vec.len();
                        let range = format!("(t.path >= ?{lo_idx} AND t.path < ?{hi_idx})");
                        if include_sub {
                            conditions.push(range);
                        } else {
                            let prefix_len = base.chars().count() as i64 + 2;
                            params_vec.push(SqlValue::Integer(prefix_len));
                            let len_idx = params_vec.len();
                            conditions.push(format!(
                                "({range} AND instr(substr(t.path, ?{len_idx}), '/') = 0 AND instr(substr(t.path, ?{len_idx}), '\\') = 0)"
                            ));
                        }
                    }
                }
                let from = if has_subfolder {
                    // Drive from `tracks.path` B-tree range scan instead of scanning every row in `folder_tracks`.
                    format!("FROM tracks t CROSS JOIN folder_tracks ft ON ft.track_id = t.id{key_join}")
                } else {
                    format!("FROM folder_tracks ft JOIN tracks t ON t.id = ft.track_id{key_join}")
                };
                (from, "ft.position ASC".to_string())
            }
            "smart-playlist" => {
                let Some(id) = query.source_id.as_deref() else {
                    return Ok(None);
                };
                let Some(playlist) = self.load_smart_playlist(id)? else {
                    return Ok(None);
                };
                if playlist.rules.is_empty() {
                    return Ok(None);
                }
                let now_ms = query.now_ms.unwrap_or_else(current_epoch_ms);
                let mut rule_sqls = Vec::with_capacity(playlist.rules.len());
                for rule in &playlist.rules {
                    rule_sqls.push(smart_rule_sql(rule, now_ms, &mut params_vec));
                }
                let joiner = if playlist.match_mode == "any" {
                    " OR "
                } else {
                    " AND "
                };
                conditions.push(format!("({})", rule_sqls.join(joiner)));
                (
                    format!("FROM tracks t{key_join}"),
                    "t.title COLLATE NOCASE ASC, t.rowid ASC".to_string(),
                )
            }
            _ => return Ok(None),
        };

        let tokens = search_tokens(query.search.as_deref());
        let mut fts_terms: Vec<String> = Vec::new();
        let mut short_tokens: Vec<String> = Vec::new();
        for token in tokens {
            if token.chars().count() >= 3 {
                fts_terms.push(format!("\"{}\"", token.replace('"', "\"\"")));
            } else {
                short_tokens.push(token);
            }
        }
        if !fts_terms.is_empty() {
            params_vec.push(SqlValue::Text(fts_terms.join(" AND ")));
            conditions.push(format!(
                "t.rowid IN (SELECT rowid FROM tracks_fts WHERE tracks_fts MATCH ?{})",
                params_vec.len()
            ));
        }
        for token in short_tokens {
            params_vec.push(SqlValue::Text(token));
            conditions.push(format!("instr(t.search_text, ?{}) > 0", params_vec.len()));
        }

        let mut match_parts: Vec<String> = Vec::new();
        if let Some(keys) = query.match_keys.as_ref().filter(|keys| !keys.is_empty()) {
            let mut placeholders = Vec::with_capacity(keys.len());
            for key in keys {
                params_vec.push(SqlValue::Text(key.to_ascii_uppercase()));
                placeholders.push(format!("?{}", params_vec.len()));
            }
            let list = placeholders.join(", ");
            // Match either the whole label ("8A", "A minor") or its leading Camelot token ("8A · Am").
            match_parts.push(format!(
                "(UPPER(TRIM(tk.key_label)) IN ({list}) OR UPPER(CASE WHEN instr(TRIM(tk.key_label), ' ') > 0 THEN substr(TRIM(tk.key_label), 1, instr(TRIM(tk.key_label), ' ') - 1) ELSE TRIM(tk.key_label) END) IN ({list}))"
            ));
        }
        if let Some(ranges) = query
            .match_bpm_ranges
            .as_ref()
            .filter(|ranges| !ranges.is_empty())
        {
            let mut range_clauses = Vec::with_capacity(ranges.len());
            for &(lo, hi) in ranges {
                params_vec.push(SqlValue::Real(lo));
                let lo_idx = params_vec.len();
                params_vec.push(SqlValue::Real(hi));
                let hi_idx = params_vec.len();
                range_clauses.push(format!("(t.bpm >= ?{lo_idx} AND t.bpm <= ?{hi_idx})"));
            }
            match_parts.push(format!("({})", range_clauses.join(" OR ")));
        }
        if !match_parts.is_empty() {
            let match_expr = format!("({})", match_parts.join(" AND "));
            if let Some(always_id) = query.always_include_track_id.as_ref() {
                params_vec.push(SqlValue::Text(always_id.clone()));
                conditions.push(format!("(t.id = ?{} OR {match_expr})", params_vec.len()));
            } else {
                conditions.push(match_expr);
            }
        }

        let where_clause = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conditions.join(" AND "))
        };

        let order_clause = match query.sort_column.as_deref() {
            Some(column) => {
                let dir = if query.sort_direction.as_deref() == Some("desc") {
                    "DESC"
                } else {
                    "ASC"
                };
                if let Some(col_order) = sort_column_sql(column, dir) {
                    format!("ORDER BY {col_order}, {default_order}")
                } else {
                    format!("ORDER BY {default_order}")
                }
            }
            None => format!("ORDER BY {default_order}"),
        };

        Ok(Some(BuiltQuery {
            from_clause,
            where_clause,
            order_clause,
            params: params_vec,
        }))
    }
}

struct BuiltQuery {
    from_clause: String,
    where_clause: String,
    order_clause: String,
    params: Vec<SqlValue>,
}

fn current_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn search_tokens(search: Option<&str>) -> Vec<String> {
    search
        .unwrap_or("")
        .split_whitespace()
        .map(|token| token.to_lowercase())
        .filter(|token| !token.is_empty())
        .collect()
}

/// Mirrors `sortTrackList` in `track-columns.ts`: missing values sort last in BOTH directions.
fn sort_column_sql(column: &str, dir: &str) -> Option<String> {
    match column {
        "title" => Some(format!(
            "(t.title = '') ASC, t.title COLLATE NOCASE {dir}"
        )),
        "artist" => Some(format!(
            "(t.artist = '') ASC, t.artist COLLATE NOCASE {dir}"
        )),
        "album" => Some(format!(
            "(t.album = '') ASC, t.album COLLATE NOCASE {dir}"
        )),
        "albumArtist" => Some(format!(
            "(t.album_artist = '') ASC, t.album_artist COLLATE NOCASE {dir}"
        )),
        "genre" => Some(format!(
            "(t.genre = '') ASC, t.genre COLLATE NOCASE {dir}"
        )),
        "disc" => Some(format!("(t.disc = '') ASC, t.disc COLLATE NOCASE {dir}")),
        "composer" => Some(format!(
            "(t.composer = '') ASC, t.composer COLLATE NOCASE {dir}"
        )),
        "key" => Some(format!(
            "(tk.key_label IS NULL OR tk.key_label = '') ASC, tk.key_label COLLATE NOCASE {dir}"
        )),
        "year" => Some(format!("(t.year IS NULL) ASC, t.year {dir}")),
        "fileCreatedAt" => Some(format!(
            "(t.file_created_at IS NULL) ASC, t.file_created_at {dir}"
        )),
        "bpm" => Some(format!("(t.bpm IS NULL) ASC, t.bpm {dir}")),
        "duration" => Some(format!("t.duration {dir}")),
        _ => None,
    }
}

/// Translates one `SmartPlaylistRule` (leaf rule or nested `all`/`any` group) into SQL.
fn smart_rule_sql(rule: &SmartPlaylistRule, now_ms: i64, params: &mut Vec<SqlValue>) -> String {
    smart_rule_sql_depth(rule, now_ms, params, 0)
}

fn smart_rule_sql_depth(
    rule: &SmartPlaylistRule,
    now_ms: i64,
    params: &mut Vec<SqlValue>,
    depth: usize,
) -> String {
    if let Some(children) = rule.rules.as_deref() {
        if children.is_empty() || depth >= 8 {
            return "0".to_string();
        }
        let joiner = if rule.match_mode.as_deref() == Some("any") {
            " OR "
        } else {
            " AND "
        };
        let parts: Vec<String> = children
            .iter()
            .map(|child| smart_rule_sql_depth(child, now_ms, params, depth + 1))
            .collect();
        return format!("({})", parts.join(joiner));
    }
    match rule.field.as_str() {
        "title" | "artist" | "album" | "genre" | "composer" | "format" => {
            let col = match rule.field.as_str() {
                "title" => "t.title",
                "artist" => "t.artist",
                "album" => "t.album",
                "genre" => "t.genre",
                "composer" => "t.composer",
                _ => "t.audio_format",
            };
            let expected = rule.value.trim().to_lowercase();
            params.push(SqlValue::Text(expected));
            let idx = params.len();
            match rule.operator.as_str() {
                "contains" => format!("instr(lower({col}), ?{idx}) > 0"),
                "notContains" => format!("instr(lower({col}), ?{idx}) = 0"),
                "containsExact" => {
                    format!("(instr(lower({col}), ?{idx}) > 0 AND contains_exact({col}, ?{idx}))")
                }
                "notContainsExact" => {
                    format!(
                        "(instr(lower({col}), ?{idx}) = 0 OR NOT contains_exact({col}, ?{idx}))"
                    )
                }
                "is" => format!("lower({col}) = ?{idx}"),
                "isNot" => format!("lower({col}) != ?{idx}"),
                "startsWith" => format!("substr(lower({col}), 1, length(?{idx})) = ?{idx}"),
                _ => "0".to_string(),
            }
        }
        "disc" | "year" | "bpm" | "duration" => {
            let Ok(expected) = rule.value.trim().parse::<f64>() else {
                return "0".to_string();
            };
            if !expected.is_finite() {
                return "0".to_string();
            }
            let (expr, present) = match rule.field.as_str() {
                "disc" => (
                    "CAST(COALESCE(t.disk_number, CASE WHEN t.disc GLOB '[0-9]*' THEN CAST(t.disc AS INTEGER) END) AS REAL)",
                    "(t.disk_number IS NOT NULL OR t.disc GLOB '[0-9]*')",
                ),
                "year" => ("CAST(t.year AS REAL)", "t.year IS NOT NULL"),
                "bpm" => ("t.bpm", "t.bpm IS NOT NULL"),
                _ => ("(t.duration / 60.0)", "t.duration > 0"),
            };
            match rule.operator.as_str() {
                "is" => {
                    params.push(SqlValue::Real(expected));
                    let idx = params.len();
                    format!("({present} AND abs({expr} - ?{idx}) < 0.5)")
                }
                "isNot" => {
                    params.push(SqlValue::Real(expected));
                    let idx = params.len();
                    format!("(NOT ({present}) OR abs({expr} - ?{idx}) >= 0.5)")
                }
                "greaterThan" => {
                    params.push(SqlValue::Real(expected));
                    let idx = params.len();
                    format!("({present} AND {expr} > ?{idx})")
                }
                "lessThan" => {
                    params.push(SqlValue::Real(expected));
                    let idx = params.len();
                    format!("({present} AND {expr} < ?{idx})")
                }
                "between" => {
                    let Some(Ok(upper)) = rule.value2.as_deref().map(|v| v.trim().parse::<f64>())
                    else {
                        return "0".to_string();
                    };
                    if !upper.is_finite() {
                        return "0".to_string();
                    }
                    params.push(SqlValue::Real(expected.min(upper)));
                    let lo = params.len();
                    params.push(SqlValue::Real(expected.max(upper)));
                    let hi = params.len();
                    format!("({present} AND {expr} >= ?{lo} AND {expr} <= ?{hi})")
                }
                _ => "0".to_string(),
            }
        }
        "modified" => {
            if rule.operator != "inLastDays" {
                return "0".to_string();
            }
            let Ok(days) = rule.value.trim().parse::<f64>() else {
                return "0".to_string();
            };
            if !days.is_finite() {
                return "0".to_string();
            }
            let cutoff = (now_ms as f64 - days * DAY_MS) as i64;
            params.push(SqlValue::Integer(cutoff));
            let idx = params.len();
            format!("(t.file_modified_at IS NOT NULL AND t.file_modified_at != 0 AND t.file_modified_at >= ?{idx})")
        }
        "loved" => {
            let exists = "EXISTS (SELECT 1 FROM favorite_tracks ft WHERE ft.track_id = t.id)";
            if rule.operator == "isNot" {
                format!("NOT {exists}")
            } else {
                exists.to_string()
            }
        }
        "tag" => {
            params.push(SqlValue::Text(rule.value.clone()));
            let idx = params.len();
            let exists = format!(
                "EXISTS (SELECT 1 FROM tag_tracks tt WHERE tt.tag_id = ?{idx} AND tt.track_id = t.id)"
            );
            if rule.operator == "isNot" {
                format!("NOT {exists}")
            } else {
                exists
            }
        }
        _ => "0".to_string(),
    }
}

/// Matches `needle` against whole delimited entries in `haystack` (case-insensitively, ignoring
/// surrounding whitespace). Common multi-value tag separators (`/`, `,`, `;`, `|`) split entries
/// unless the separator itself appears in `needle` (so `"AC/DC"` matches `"Rock, AC/DC"`), while
/// spaces stay inside an entry (so `"House"` matches `"House / Tech House"` but not `"Afro House"`).
fn contains_exact_value(haystack: &str, needle: &str) -> bool {
    const DELIMITERS: [char; 4] = ['/', ',', ';', '|'];
    let needle = needle.trim();
    if needle.is_empty() {
        return false;
    }
    let needle_lower = needle.to_lowercase();
    let is_sep = |ch: char| DELIMITERS.contains(&ch) && !needle.contains(ch);
    haystack.split(is_sep).any(|part| {
        let part = part.trim();
        if part.is_ascii() && needle_lower.is_ascii() {
            part.eq_ignore_ascii_case(&needle_lower)
        } else {
            part.to_lowercase() == needle_lower
        }
    })
}

fn ensure_track_columns(connection: &Connection) -> Result<()> {
    let mut existing: HashSet<String> = HashSet::new();
    {
        let mut stmt = connection.prepare("PRAGMA table_info(tracks)")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
        for row in rows {
            existing.insert(row?);
        }
    }
    for (name, definition) in TRACK_COLUMNS_DDL {
        if !existing.contains(*name) {
            connection.execute(
                &format!("ALTER TABLE tracks ADD COLUMN {name} {definition}"),
                [],
            )?;
        }
    }
    Ok(())
}

fn create_indexes(connection: &Connection) -> Result<()> {
    connection.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_tracks_title ON tracks(title COLLATE NOCASE);
         CREATE INDEX IF NOT EXISTS idx_tracks_title_sort ON tracks((title = ''), title COLLATE NOCASE);
         CREATE INDEX IF NOT EXISTS idx_tracks_title_sort_desc ON tracks((title = '') ASC, title COLLATE NOCASE DESC);
         CREATE INDEX IF NOT EXISTS idx_tracks_artist_sort ON tracks((artist = ''), artist COLLATE NOCASE, title COLLATE NOCASE);
         CREATE INDEX IF NOT EXISTS idx_tracks_artist_sort_desc ON tracks((artist = '') ASC, artist COLLATE NOCASE DESC, title COLLATE NOCASE ASC);
         CREATE INDEX IF NOT EXISTS idx_tracks_album_sort ON tracks((album = ''), album COLLATE NOCASE, title COLLATE NOCASE);
         CREATE INDEX IF NOT EXISTS idx_tracks_album_sort_desc ON tracks((album = '') ASC, album COLLATE NOCASE DESC, title COLLATE NOCASE ASC);
         CREATE INDEX IF NOT EXISTS idx_tracks_bpm_sort ON tracks((bpm IS NULL), bpm, title COLLATE NOCASE);
         CREATE INDEX IF NOT EXISTS idx_tracks_bpm_sort_desc ON tracks((bpm IS NULL) ASC, bpm DESC, title COLLATE NOCASE ASC);
         CREATE INDEX IF NOT EXISTS idx_tracks_year_sort ON tracks((year IS NULL), year, title COLLATE NOCASE);
         CREATE INDEX IF NOT EXISTS idx_tracks_year_sort_desc ON tracks((year IS NULL) ASC, year DESC, title COLLATE NOCASE ASC);
         CREATE INDEX IF NOT EXISTS idx_tracks_artist_cover ON tracks(artist_id, artist_display, artwork_src);
         CREATE INDEX IF NOT EXISTS idx_tracks_album_cover ON tracks(album_id, album_display, artist_display, year, artwork_src);
         CREATE INDEX IF NOT EXISTS idx_tracks_artist_id ON tracks(artist_id, title COLLATE NOCASE);
         CREATE INDEX IF NOT EXISTS idx_tracks_album_id ON tracks(album_id, disk_number, track_number, title COLLATE NOCASE);
         CREATE INDEX IF NOT EXISTS idx_tracks_folder_id ON tracks(folder_id);
         CREATE INDEX IF NOT EXISTS idx_tracks_path ON tracks(path);
         CREATE INDEX IF NOT EXISTS idx_tracks_path_nocase ON tracks(path COLLATE NOCASE);
         CREATE INDEX IF NOT EXISTS idx_tracks_year ON tracks(year);
         CREATE INDEX IF NOT EXISTS idx_tracks_bpm ON tracks(bpm);
         CREATE INDEX IF NOT EXISTS idx_tracks_duration ON tracks(duration);
         CREATE INDEX IF NOT EXISTS idx_tracks_modified ON tracks(file_modified_at);
         CREATE INDEX IF NOT EXISTS idx_tag_tracks_track ON tag_tracks(track_id, tag_id);
         CREATE INDEX IF NOT EXISTS idx_playlist_tracks_track ON playlist_tracks(track_id);
         CREATE INDEX IF NOT EXISTS idx_folder_tracks_track ON folder_tracks(track_id);
         CREATE INDEX IF NOT EXISTS idx_folder_tracks_track_pos ON folder_tracks(track_id, folder_id, position);",
    )?;
    Ok(())
}

fn ensure_fts(connection: &Connection) -> Result<()> {
    let exists: bool = connection
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'tracks_fts'",
            [],
            |_| Ok(true),
        )
        .optional()?
        .unwrap_or(false);
    connection.execute_batch(
        "CREATE VIRTUAL TABLE IF NOT EXISTS tracks_fts USING fts5(
             search_text,
             content='tracks',
             content_rowid='rowid',
             tokenize='trigram'
         );
         CREATE TRIGGER IF NOT EXISTS tracks_fts_ai AFTER INSERT ON tracks BEGIN
             INSERT INTO tracks_fts(rowid, search_text) VALUES (new.rowid, new.search_text);
         END;
         CREATE TRIGGER IF NOT EXISTS tracks_fts_ad AFTER DELETE ON tracks BEGIN
             INSERT INTO tracks_fts(tracks_fts, rowid, search_text) VALUES ('delete', old.rowid, old.search_text);
         END;
         CREATE TRIGGER IF NOT EXISTS tracks_fts_au AFTER UPDATE OF search_text ON tracks BEGIN
             INSERT INTO tracks_fts(tracks_fts, rowid, search_text) VALUES ('delete', old.rowid, old.search_text);
             INSERT INTO tracks_fts(rowid, search_text) VALUES (new.rowid, new.search_text);
         END;",
    )?;
    if !exists {
        connection.execute("INSERT INTO tracks_fts(tracks_fts) VALUES ('rebuild')", [])?;
    }
    Ok(())
}

fn migrate_if_needed(connection: &mut Connection) -> Result<()> {
    let version: Option<String> = connection
        .query_row("SELECT value FROM meta WHERE key = 'schema'", [], |row| row.get(0))
        .optional()?;
    match version.as_deref() {
        Some("1") => {}
        Some("2") => {
            connection.execute(
                "UPDATE meta SET value = ?1 WHERE key = 'schema'",
                params![SCHEMA_VERSION],
            )?;
            let _ = connection.execute("DELETE FROM meta WHERE key = 'summary'", []);
            return Ok(());
        }
        _ => return Ok(()),
    }
    let tx = connection.transaction()?;
    {
        let mut read = tx.prepare("SELECT id, json FROM tracks")?;
        let mut pairs: Vec<(String, String)> = Vec::new();
        let rows = read.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
        for row in rows {
            pairs.push(row?);
        }
        drop(read);
        let mut update = tx.prepare(
            "UPDATE tracks SET
                folder_id = ?2, path = ?3, file_name = ?4, title = ?5, artist = ?6,
                album = ?7, album_artist = ?8, artist_id = ?9, artist_display = ?10,
                album_id = ?11, album_display = ?12, genre = ?13, composer = ?14,
                disc = ?15, audio_format = ?16, year = ?17, track_number = ?18,
                disk_number = ?19, bpm = ?20, duration = ?21, file_modified_at = ?22,
                file_created_at = ?23, artwork_src = ?24, search_text = ?25
             WHERE id = ?1",
        )?;
        for (id, json) in pairs {
            let c = extract_track_columns(&json);
            update.execute(params![
                id,
                c.folder_id,
                c.path,
                c.file_name,
                c.title,
                c.artist,
                c.album,
                c.album_artist,
                c.artist_id,
                c.artist_display,
                c.album_id,
                c.album_display,
                c.genre,
                c.composer,
                c.disc,
                c.audio_format,
                c.year,
                c.track_number,
                c.disk_number,
                c.bpm,
                c.duration,
                c.file_modified_at,
                c.file_created_at,
                c.artwork_src,
                c.search_text,
            ])?;
        }
        let mut state_pairs: Vec<(String, String)> = Vec::new();
        {
            let mut state_stmt = tx.prepare("SELECT key, json FROM state")?;
            let rows = state_stmt
                .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
            for row in rows {
                state_pairs.push(row?);
            }
        }
        for (key, json) in state_pairs {
            sync_state_index(&tx, &key, &json)?;
        }
    }
    tx.execute(
        "UPDATE meta SET value = ?1 WHERE key = 'schema'",
        params![SCHEMA_VERSION],
    )?;
    tx.commit()?;
    Ok(())
}

fn sync_state_index(tx: &Transaction<'_>, key: &str, json: &str) -> Result<()> {
    match key {
        "favoriteTrackIds" => {
            tx.execute("DELETE FROM favorite_tracks", [])?;
            if let Ok(ids) = serde_json::from_str::<Vec<String>>(json) {
                let mut stmt = tx.prepare_cached(
                    "INSERT OR IGNORE INTO favorite_tracks (position, track_id) VALUES (?1, ?2)",
                )?;
                for (pos, track_id) in ids.iter().enumerate() {
                    stmt.execute(params![pos as i64, track_id])?;
                }
            }
        }
        "tags" => {
            tx.execute("DELETE FROM tag_tracks", [])?;
            if let Ok(tags) = serde_json::from_str::<Vec<IndexedTag>>(json) {
                let mut stmt = tx.prepare_cached(
                    "INSERT OR IGNORE INTO tag_tracks (tag_id, position, track_id) VALUES (?1, ?2, ?3)",
                )?;
                for tag in tags {
                    for (pos, track_id) in tag.track_ids.iter().enumerate() {
                        stmt.execute(params![&tag.id, pos as i64, track_id])?;
                    }
                }
            }
        }
        "playlists" => {
            tx.execute("DELETE FROM playlist_tracks", [])?;
            if let Ok(playlists) = serde_json::from_str::<Vec<IndexedPlaylist>>(json) {
                let mut stmt = tx.prepare_cached(
                    "INSERT INTO playlist_tracks (playlist_id, position, track_id) VALUES (?1, ?2, ?3)",
                )?;
                for playlist in playlists {
                    for (pos, track_id) in playlist.track_ids.iter().enumerate() {
                        stmt.execute(params![&playlist.id, pos as i64, track_id])?;
                    }
                }
            }
        }
        "folders" => {
            tx.execute("DELETE FROM folder_tracks", [])?;
            tx.execute("DELETE FROM folder_roots", [])?;
            if let Ok(folders) = serde_json::from_str::<Vec<IndexedFolder>>(json) {
                let mut root_stmt = tx.prepare_cached(
                    "INSERT OR REPLACE INTO folder_roots (folder_id, path) VALUES (?1, ?2)",
                )?;
                let mut track_stmt = tx.prepare_cached(
                    "INSERT INTO folder_tracks (folder_id, position, track_id) VALUES (?1, ?2, ?3)",
                )?;
                for folder in folders {
                    root_stmt.execute(params![&folder.id, &folder.path])?;
                    for (pos, track_id) in folder.track_ids.iter().enumerate() {
                        track_stmt.execute(params![&folder.id, pos as i64, track_id])?;
                    }
                }
            }
        }
        "trackKeys" => {
            tx.execute("DELETE FROM track_keys", [])?;
            if let Ok(keys) = serde_json::from_str::<HashMap<String, String>>(json) {
                let mut stmt = tx.prepare_cached(
                    "INSERT OR REPLACE INTO track_keys (track_id, key_label) VALUES (?1, ?2)",
                )?;
                for (track_id, label) in keys {
                    stmt.execute(params![track_id, label])?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FolderTreeNodeOut {
    path: String,
    name: String,
    track_count: u64,
    direct_track_count: u64,
    children: Vec<FolderTreeNodeOut>,
}

/// O(1) child-indexed tree builder for `get_folder_trees_json` (avoids O(dirs) linear scans and
/// per-track path allocations on 100k+ track libraries).
struct FolderNodeBuilder {
    path: String,
    name: String,
    track_count: u64,
    direct_track_count: u64,
    child_index: HashMap<String, usize>,
    children: Vec<FolderNodeBuilder>,
}

impl FolderNodeBuilder {
    fn new(path: String, name: String) -> Self {
        Self {
            path,
            name,
            track_count: 0,
            direct_track_count: 0,
            child_index: HashMap::new(),
            children: Vec::new(),
        }
    }

    fn insert(&mut self, relative_path: &str, sep: char) {
        // Walk every non-empty component except the last (the file name), with zero Vec allocs.
        let mut iter = relative_path.split(['/', '\\']).filter(|s| !s.is_empty());
        let Some(mut prev) = iter.next() else {
            return;
        };
        self.track_count += 1;
        let mut current = self;
        for next in iter {
            let dir = prev;
            let idx = if let Some(&existing) = current.child_index.get(dir) {
                existing
            } else {
                let base = current.path.trim_end_matches(['/', '\\']);
                let mut child_path = String::with_capacity(base.len() + 1 + dir.len());
                child_path.push_str(base);
                child_path.push(sep);
                child_path.push_str(dir);
                let new_idx = current.children.len();
                current.child_index.insert(dir.to_string(), new_idx);
                current
                    .children
                    .push(FolderNodeBuilder::new(child_path, dir.to_string()));
                new_idx
            };
            current = &mut current.children[idx];
            current.track_count += 1;
            prev = next;
        }
        current.direct_track_count += 1;
    }

    fn into_sorted_out(self) -> FolderTreeNodeOut {
        let mut children: Vec<FolderTreeNodeOut> = self
            .children
            .into_iter()
            .map(FolderNodeBuilder::into_sorted_out)
            .collect();
        children.sort_by_cached_key(|a| a.name.to_lowercase());
        FolderTreeNodeOut {
            path: self.path,
            name: self.name,
            track_count: self.track_count,
            direct_track_count: self.direct_track_count,
            children,
        }
    }
}

fn normalize_dup_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut prev_space = true;
    for ch in value.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower);
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

fn push_json_string(out: &mut String, value: &str) {
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            control if (control as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", control as u32));
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> (LibraryDb, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "playhead-library-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("library.sqlite");
        (LibraryDb::open(&path).unwrap(), dir)
    }

    #[test]
    fn file_created_sort() {
        let (mut db, dir) = temp_db();
        db.apply(&LibraryPatch {
            upserts: vec![
                ("unknown".into(), r#"{"id":"unknown"}"#.into()),
                ("early".into(), r#"{"id":"early"}"#.into()),
                (
                    "late".into(),
                    r#"{"id":"late","fileCreatedAt":1002}"#.into(),
                ),
            ],
            ..Default::default()
        })
        .unwrap();
        db.apply(&LibraryPatch {
            upserts: vec![(
                "early".into(),
                r#"{"id":"early","fileCreatedAt":1001}"#.into(),
            )],
            ..Default::default()
        })
        .unwrap();
        drop(db);
        let db = LibraryDb::open(&dir.join("library.sqlite")).unwrap();
        let sorted = |direction: &str| {
            db.query_track_ids(&TrackQuery {
                source_type: "library-tracks".into(),
                sort_column: Some("fileCreatedAt".into()),
                sort_direction: Some(direction.into()),
                ..Default::default()
            })
            .unwrap()
        };
        assert_eq!(sorted("asc"), ["early", "late", "unknown"]);
        assert_eq!(sorted("desc"), ["late", "early", "unknown"]);

        let path = dir.join("replacement.mp3");
        std::fs::write(&path, []).unwrap();
        assert!(db
            .relink_track_path("late", path.to_str().unwrap())
            .unwrap());
        let rows = db.get_tracks_by_ids(&["late".into()]).unwrap();
        let row: serde_json::Value = serde_json::from_str(&rows[0]).unwrap();
        let created = path
            .metadata()
            .unwrap()
            .created()
            .ok()
            .map(|time| time.duration_since(UNIX_EPOCH).unwrap().as_millis() as i64);
        assert_eq!(row["fileCreatedAt"].as_i64(), created);
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn round_trips_patches_in_insertion_order() {
        let (mut db, dir) = temp_db();
        assert!(!db.is_initialized().unwrap());
        db.apply(&LibraryPatch {
            replace_tracks: true,
            upserts: vec![
                ("b".into(), r#"{"id":"b","title":"B"}"#.into()),
                ("a\"q".into(), r#"{"id":"a\"q","title":"A"}"#.into()),
            ],
            state: vec![
                ("folders".into(), "[]".into()),
                ("selectedSource".into(), "null".into()),
            ],
            ..LibraryPatch::default()
        })
        .unwrap();
        assert!(db.is_initialized().unwrap());
        db.apply(&LibraryPatch {
            upserts: vec![
                ("b".into(), r#"{"id":"b","title":"B2"}"#.into()),
                ("c".into(), r#"{"id":"c"}"#.into()),
            ],
            deletes: vec!["a\"q".into()],
            ..LibraryPatch::default()
        })
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&db.load_json().unwrap()).unwrap();
        let ids: Vec<&String> = value["tracks"].as_object().unwrap().keys().collect();
        assert_eq!(ids, vec!["b", "c"]);
        assert_eq!(value["tracks"]["b"]["title"], "B2");
        assert_eq!(value["folders"], serde_json::json!([]));
        assert!(value["selectedSource"].is_null());
        assert_eq!(db.track_count().unwrap(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn counts_duplicate_sets_like_the_finder() {
        let (mut db, dir) = temp_db();
        let track = |id: &str, title: &str, artist: &str, duration: f64, path: &str| {
            (
                id.to_string(),
                format!(
                    r#"{{"id":"{id}","title":"{title}","artist":"{artist}","duration":{duration},"path":"{path}"}}"#
                ),
            )
        };
        db.apply(&LibraryPatch {
            replace_tracks: true,
            upserts: vec![
                track("a1", "Alpha", "DJ A", 300.0, "/m/a1.flac"),
                track("a2", "alpha", "dj a", 301.5, "/m/a2.mp3"),
                track("a3", "Alpha", "DJ A", 360.0, "/m/a3.mp3"),
                track("b1", "Beta", "DJ B", 200.0, "/m/b1.mp3"),
                track("b2", "Beta", "DJ B", 199.0, "/m/b2.mp3"),
                track("c1", "Gamma", "DJ C", 100.0, "/m/c1.mp3"),
            ],
            ..LibraryPatch::default()
        })
        .unwrap();
        assert_eq!(db.count_duplicate_groups().unwrap(), 2);
        assert_eq!(db.find_duplicate_groups().unwrap().len(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn migrates_v1_database_and_runs_indexed_queries() {
        let dir = std::env::temp_dir().join(format!(
            "playhead-library-v1-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.sqlite");
        // Seed a legacy v1 database with only (id, json) columns.
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 CREATE TABLE tracks (id TEXT PRIMARY KEY, json TEXT NOT NULL);
                 CREATE TABLE state (key TEXT PRIMARY KEY, json TEXT NOT NULL);
                 INSERT INTO meta VALUES ('schema', '1');",
            )
            .unwrap();
            conn.execute(
                "INSERT INTO tracks VALUES (?1, ?2)",
                params![
                    "t1",
                    r#"{"id":"t1","folderId":"f1","path":"/music/sub/a.flac","fileName":"a.flac","title":"Alpha","artist":"DJ A","album":"Set","genre":"Techno","bpm":130,"year":2024,"duration":300,"audioFormat":"FLAC","fileModifiedAt":1700000000000}"#
                ],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO tracks VALUES (?1, ?2)",
                params![
                    "t2",
                    r#"{"id":"t2","folderId":"f1","path":"/music/b.mp3","fileName":"b.mp3","title":"Beta","artist":"DJ B","album":"Set","genre":"House","duration":180,"audioFormat":"MPEG","fileModifiedAt":1600000000000}"#
                ],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO state VALUES ('favoriteTrackIds', '[\"t1\"]')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO state VALUES ('folders', '[{\"id\":\"f1\",\"name\":\"Music\",\"path\":\"/music\",\"trackIds\":[\"t2\",\"t1\"]}]')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO state VALUES ('tags', '[{\"id\":\"tag1\",\"name\":\"Peak\",\"trackIds\":[\"t1\"]}]')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO state VALUES ('trackKeys', '{\"t1\":\"8A · Am\"}')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO state VALUES ('smartPlaylists', '[{\"id\":\"sp1\",\"name\":\"Fast Techno\",\"match\":\"all\",\"rules\":[{\"id\":\"r1\",\"field\":\"genre\",\"operator\":\"contains\",\"value\":\"techno\"},{\"id\":\"r2\",\"field\":\"bpm\",\"operator\":\"between\",\"value\":\"125\",\"value2\":\"135\"},{\"id\":\"r3\",\"field\":\"loved\",\"operator\":\"is\",\"value\":\"true\"},{\"id\":\"r4\",\"field\":\"tag\",\"operator\":\"is\",\"value\":\"tag1\"}]}]')",
                [],
            )
            .unwrap();
        }

        // Open with v2: migrates transparently!
        let db = LibraryDb::open(&path).unwrap();
        let summary = db.library_summary().unwrap();
        assert_eq!(summary.track_count, 2);
        assert_eq!(summary.artist_count, 2);
        assert_eq!(summary.favorite_count, 1);
        assert!((summary.total_duration - 480.0).abs() < 1e-6);

        // Smart playlist match
        let sp = db
            .query_track_ids(&TrackQuery {
                source_type: "smart-playlist".into(),
                source_id: Some("sp1".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(sp, vec!["t1"]);

        let missing: i64 = db
            .connection
            .query_row(
                "SELECT COUNT(*) FROM tracks WHERE file_created_at IS NULL",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(missing, 2);

        // Missing BPM stays at end in BOTH asc and desc directions!
        let bpm_desc = db
            .query_track_ids(&TrackQuery {
                source_type: "library-tracks".into(),
                sort_column: Some("bpm".into()),
                sort_direction: Some("desc".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(bpm_desc, vec!["t1", "t2"]);
        let bpm_asc = db
            .query_track_ids(&TrackQuery {
                source_type: "library-tracks".into(),
                sort_column: Some("bpm".into()),
                sort_direction: Some("asc".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(bpm_asc, vec!["t1", "t2"]);

        // Subfolder filter (direct only vs recursive)
        let direct = db
            .query_track_ids(&TrackQuery {
                source_type: "folder".into(),
                source_id: Some("f1".into()),
                subfolder_path: Some("/music".into()),
                include_subfolders: Some(false),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(direct, vec!["t2"]);
        let recursive = db
            .query_track_ids(&TrackQuery {
                source_type: "folder".into(),
                source_id: Some("f1".into()),
                subfolder_path: Some("/music".into()),
                include_subfolders: Some(true),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(recursive, vec!["t2", "t1"]);

        // Artists & Albums
        let artists = db.list_artists(Some("dj a"), 0, 50).unwrap();
        assert_eq!(artists.total, 1);
        assert_eq!(artists.items[0].name, "DJ A");

        let albums = db.list_albums(None, 0, 50).unwrap();
        assert_eq!(albums.total, 2);

        // Harmonic & BPM match filter (t1 has "8A · Am" and BPM 128; t2 has neither).
        let matched = db
            .query_track_ids(&TrackQuery {
                source_type: "library-tracks".into(),
                match_keys: Some(vec!["8A".into(), "7A".into(), "9A".into(), "8B".into()]),
                match_bpm_ranges: Some(vec![(120.0, 136.0)]),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(matched, vec!["t1"]);
        let with_playing = db
            .query_track_ids(&TrackQuery {
                source_type: "library-tracks".into(),
                match_keys: Some(vec!["8A".into()]),
                match_bpm_ranges: Some(vec![(120.0, 136.0)]),
                always_include_track_id: Some("t2".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(with_playing, vec!["t1", "t2"]);

        // Play history + Recently Played query
        db.record_play("t2", 1_000).unwrap();
        db.record_play("t1", 2_000).unwrap();
        let recent = db
            .query_track_ids(&TrackQuery {
                source_type: "recently-played".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(recent, vec!["t1", "t2"]);
        assert_eq!(db.library_summary().unwrap().recently_played_count, 2);

        // Relink track path in place (preserving track_id)
        assert!(db.relink_track_path("t1", "/moved/alpha.flac").unwrap());
        let relinked = db.get_tracks_by_ids(&["t1".into()]).unwrap();
        assert!(relinked[0].contains("/moved/alpha.flac"));

        // Fetch by ids preserves order
        let fetched = db.get_tracks_by_ids(&["t2".into(), "t1".into()]).unwrap();
        assert_eq!(fetched.len(), 2);
        assert!(fetched[0].contains("\"Beta\""));
        assert!(fetched[1].contains("\"Alpha\""));

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn smart_playlist_filters_by_disc_number_and_disc_text() {
        let dir = std::env::temp_dir().join(format!(
            "playhead-db-disc-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut db = LibraryDb::open(&dir.join("library.sqlite")).unwrap();

        let t1 = r#"{"id":"d1","path":"/m/1.mp3","fileName":"1.mp3","title":"One","artist":"A","diskNumber":1,"duration":100,"folderId":"f"}"#;
        let t2 = r#"{"id":"d2","path":"/m/2.mp3","fileName":"2.mp3","title":"Two","artist":"A","disc":"2/3","diskNumber":2,"duration":100,"folderId":"f"}"#;
        let t3 = r#"{"id":"d3","path":"/m/3.mp3","fileName":"3.mp3","title":"Three","artist":"A","disc":"3/4","duration":100,"folderId":"f"}"#;
        let t4 = r#"{"id":"d4","path":"/m/4.mp3","fileName":"4.mp3","title":"None","artist":"A","duration":100,"folderId":"f"}"#;

        db.apply(&LibraryPatch {
            upserts: vec![
                ("d1".into(), t1.into()),
                ("d2".into(), t2.into()),
                ("d3".into(), t3.into()),
                ("d4".into(), t4.into()),
            ],
            ..Default::default()
        })
        .unwrap();

        assert_eq!(
            db.count_smart_playlist_draft(
                "all",
                r#"[{"field":"disc","operator":"is","value":"2"}]"#,
                None
            )
            .unwrap(),
            1
        );
        assert_eq!(
            db.count_smart_playlist_draft(
                "all",
                r#"[{"field":"disc","operator":"is","value":"3"}]"#,
                None
            )
            .unwrap(),
            1
        );
        assert_eq!(
            db.count_smart_playlist_draft(
                "all",
                r#"[{"field":"disc","operator":"isNot","value":"2"}]"#,
                None
            )
            .unwrap(),
            3
        );
        assert_eq!(
            db.count_smart_playlist_draft(
                "all",
                r#"[{"field":"disc","operator":"between","value":"1","value2":"2"}]"#,
                None
            )
            .unwrap(),
            2
        );
        assert_eq!(
            db.count_smart_playlist_draft(
                "all",
                r#"[{"field":"disc","operator":"greaterThan","value":"1"}]"#,
                None
            )
            .unwrap(),
            2
        );

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn smart_playlist_contains_exact_matches_whole_entries_only() {
        let dir = std::env::temp_dir().join(format!(
            "playhead-db-exact-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut db = LibraryDb::open(&dir.join("library.sqlite")).unwrap();

        let tracks = [
            ("g1", r#"{"id":"g1","path":"/m/1.mp3","fileName":"1.mp3","title":"A","artist":"AC/DC","genre":"House","duration":100,"folderId":"f"}"#),
            ("g2", r#"{"id":"g2","path":"/m/2.mp3","fileName":"2.mp3","title":"B","artist":"Rock, AC/DC","genre":"House / Tech House","duration":100,"folderId":"f"}"#),
            ("g3", r#"{"id":"g3","path":"/m/3.mp3","fileName":"3.mp3","title":"C","artist":"DJ","genre":"Dance Pop / Afro House","duration":100,"folderId":"f"}"#),
            ("g4", r#"{"id":"g4","path":"/m/4.mp3","fileName":"4.mp3","title":"D","artist":"DJ","genre":"Tech House; Electro House","duration":100,"folderId":"f"}"#),
            ("g5", r#"{"id":"g5","path":"/m/5.mp3","fileName":"5.mp3","title":"E","artist":"DJ","genre":"Deep House, House","duration":100,"folderId":"f"}"#),
        ];

        db.apply(&LibraryPatch {
            upserts: tracks
                .iter()
                .map(|(id, json)| ((*id).into(), (*json).into()))
                .collect(),
            ..Default::default()
        })
        .unwrap();

        // "House" matches g1 ("House"), g2 ("House / Tech House"), g5 ("Deep House, House"),
        // and excludes g3 ("Dance Pop / Afro House") and g4 ("Tech House; Electro House").
        assert_eq!(
            db.count_smart_playlist_draft(
                "all",
                r#"[{"field":"genre","operator":"containsExact","value":"House"}]"#,
                None
            )
            .unwrap(),
            3
        );
        assert_eq!(
            db.count_smart_playlist_draft(
                "all",
                r#"[{"field":"genre","operator":"notContainsExact","value":"House"}]"#,
                None
            )
            .unwrap(),
            2
        );
        // Multi-word exact entries still match cleanly.
        assert_eq!(
            db.count_smart_playlist_draft(
                "all",
                r#"[{"field":"genre","operator":"containsExact","value":"Afro House"}]"#,
                None
            )
            .unwrap(),
            1
        );
        assert_eq!(
            db.count_smart_playlist_draft(
                "all",
                r#"[{"field":"genre","operator":"containsExact","value":"Tech House"}]"#,
                None
            )
            .unwrap(),
            2
        );
        // Delimiters present in the needle itself (like `/` in "AC/DC") are preserved.
        assert_eq!(
            db.count_smart_playlist_draft(
                "all",
                r#"[{"field":"artist","operator":"containsExact","value":"AC/DC"}]"#,
                None
            )
            .unwrap(),
            2
        );

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn nested_subfolder_query_matches_folder_tree_counts() {
        let dir = std::env::temp_dir().join(format!(
            "playhead-db-nested-subfolder-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut db = LibraryDb::open(&dir.join("library.sqlite")).unwrap();
        let folder = serde_json::json!([{
            "id": "music",
            "name": "Music",
            "path": "/Music",
            "trackIds": ["t1", "t2", "t3"]
        }]);
        let tracks = [
            ("t1", r#"{"id":"t1","folderId":"music","path":"/Music/2025/01/a.mp3","fileName":"a.mp3","title":"A","artist":"DJ","duration":180.0}"#),
            ("t2", r#"{"id":"t2","folderId":"music","path":"/Music/2025/02/b.mp3","fileName":"b.mp3","title":"B","artist":"DJ","duration":180.0}"#),
            ("t3", r#"{"id":"t3","folderId":"music","path":"/Music/2025-bonus/c.mp3","fileName":"c.mp3","title":"C","artist":"DJ","duration":180.0}"#),
        ];
        db.apply(&LibraryPatch {
            upserts: tracks
                .iter()
                .map(|(id, json)| ((*id).into(), (*json).into()))
                .collect(),
            state: vec![("folders".into(), folder.to_string())],
            ..Default::default()
        })
        .unwrap();

        let year_tracks = db
            .query_track_ids(&TrackQuery {
                source_type: "folder".into(),
                source_id: Some("music".into()),
                subfolder_path: Some("/Music/2025".into()),
                include_subfolders: Some(true),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(year_tracks, vec!["t1", "t2"]);

        let trees: serde_json::Value =
            serde_json::from_str(&db.get_folder_trees_json().unwrap()).unwrap();
        let year_node = trees[0]["children"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["path"] == "/Music/2025")
            .unwrap();
        assert_eq!(year_node["trackCount"].as_u64(), Some(year_tracks.len() as u64));

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn smart_playlist_nested_groups_combine_any_and_all() {
        let dir = std::env::temp_dir().join(format!(
            "playhead-db-nested-smart-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut db = LibraryDb::open(&dir.join("library.sqlite")).unwrap();

        let tracks = [
            ("t1", r#"{"id":"t1","path":"/m/1.mp3","fileName":"1.mp3","title":"A","artist":"DJ","genre":"House","diskNumber":1,"duration":100,"folderId":"f"}"#),
            ("t2", r#"{"id":"t2","path":"/m/2.mp3","fileName":"2.mp3","title":"B","artist":"DJ","genre":"Techno","diskNumber":1,"duration":100,"folderId":"f"}"#),
            ("t3", r#"{"id":"t3","path":"/m/3.mp3","fileName":"3.mp3","title":"C","artist":"DJ","genre":"House","diskNumber":2,"duration":100,"folderId":"f"}"#),
            ("t4", r#"{"id":"t4","path":"/m/4.mp3","fileName":"4.mp3","title":"D","artist":"DJ","genre":"Jazz","diskNumber":1,"duration":100,"folderId":"f"}"#),
            ("t5", r#"{"id":"t5","path":"/m/5.mp3","fileName":"5.mp3","title":"E","artist":"DJ","genre":"Afro House","diskNumber":1,"duration":100,"folderId":"f"}"#),
        ];
        let rules_json = r#"[
            {"id":"r1","field":"disc","operator":"is","value":"1"},
            {"id":"g1","match":"any","rules":[
                {"id":"r2","field":"genre","operator":"containsExact","value":"House"},
                {"id":"r3","field":"genre","operator":"containsExact","value":"Techno"}
            ]}
        ]"#;
        let smart_playlists = format!(
            r#"[{{"id":"sp-nested","name":"Disc 1 Club","match":"all","rules":{rules_json}}}]"#
        );

        db.apply(&LibraryPatch {
            upserts: tracks
                .iter()
                .map(|(id, json)| ((*id).into(), (*json).into()))
                .collect(),
            state: vec![("smartPlaylists".into(), smart_playlists)],
            ..Default::default()
        })
        .unwrap();

        // Only t1 (House, Disc 1) and t2 (Techno, Disc 1) match:
        // t3 is Disc 2, t4 is Jazz, t5 is Afro House (not exact "House").
        assert_eq!(db.count_smart_playlist_draft("all", rules_json, None).unwrap(), 2);
        let ids = db
            .query_track_ids(&TrackQuery {
                source_type: "smart-playlist".into(),
                source_id: Some("sp-nested".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ids, vec!["t1", "t2"]);

        std::fs::remove_dir_all(dir).unwrap();
    }
}
