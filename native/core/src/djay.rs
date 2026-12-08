//! Read-only reader for Algoriddim djay Pro's `MediaLibrary.db` (YapDatabase on SQLite).
//!
//! Never writes to or modifies the user's djay Pro database: opens strictly read-only, falling
//! back to SQLite's `immutable=1` URI mode when djay Pro holds a write lock.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

/// Raw TSAF blobs extracted from the `database2` table of a djay Pro `MediaLibrary.db`.
#[derive(Debug, Default)]
pub struct DjayRawDatabase {
    /// `(track_key, tsaf_bytes)` from `localMediaItemLocations`.
    pub locations: Vec<(String, Vec<u8>)>,
    /// `(track_key, tsaf_bytes)` from `mediaItemTitleIDs`.
    pub title_ids: Vec<(String, Vec<u8>)>,
    /// `(track_key, tsaf_bytes)` from `mediaItemUserData`.
    pub user_data: Vec<(String, Vec<u8>)>,
}

/// Resolves a user-chosen path (either a `.djayMediaLibrary` bundle directory, the containing
/// `djay Media Library` folder, or `MediaLibrary.db` directly) to the SQLite database file.
pub fn resolve_database_path(path: &Path) -> Option<PathBuf> {
    if path.is_dir() {
        let candidate = path.join("MediaLibrary.db");
        if candidate.is_file() {
            return Some(candidate);
        }
        return None;
    }
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    None
}

/// Returns whether `path` looks like a djay Pro library bundle or SQLite database file.
pub fn is_djay_library_path(path: &Path) -> bool {
    if path.is_dir() {
        return path.join("MediaLibrary.db").is_file();
    }
    if path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("MediaLibrary.db"))
    {
        return true;
    }
    matches!(
        path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(),
        Some("db" | "sqlite" | "sqlite3" | "djaymedialibrary")
    )
}

/// Default location of djay Pro's `MediaLibrary.db` on this platform, if it exists on disk.
pub fn default_database_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    let home = PathBuf::from(home);
    let candidates = [
        home.join("Music/djay/djay Media Library.djayMediaLibrary/MediaLibrary.db"),
        home.join("Music/djay/djay Media Library/MediaLibrary.db"),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

fn open_read_only(db_path: &Path) -> std::result::Result<Connection, rusqlite::Error> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    match Connection::open_with_flags(db_path, flags) {
        Ok(conn) => {
            let _ = conn.busy_timeout(Duration::from_secs(2));
            Ok(conn)
        }
        Err(_) => {
            // Fall back to immutable read-only URI when djay Pro holds a WAL/SHM lock.
            let encoded = db_path
                .to_string_lossy()
                .replace('%', "%25")
                .replace('?', "%3F")
                .replace('#', "%23");
            let uri = format!("file:{encoded}?mode=ro&immutable=1");
            Connection::open_with_flags(
                uri,
                OpenFlags::SQLITE_OPEN_READ_ONLY
                    | OpenFlags::SQLITE_OPEN_URI
                    | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )
        }
    }
}

fn query_rows(conn: &Connection) -> std::result::Result<DjayRawDatabase, rusqlite::Error> {
    let has_table: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='database2')",
            [],
            |row| row.get(0),
        )?;
    if !has_table {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }
    let mut stmt = conn.prepare(
        "SELECT collection, key, data FROM database2 \
         WHERE collection IN ('localMediaItemLocations', 'mediaItemTitleIDs', 'mediaItemUserData') \
           AND data IS NOT NULL",
    )?;
    let mut out = DjayRawDatabase::default();
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let collection: String = row.get(0)?;
        let key: String = row.get(1)?;
        let data: Vec<u8> = row.get(2)?;
        match collection.as_str() {
            "localMediaItemLocations" => out.locations.push((key, data)),
            "mediaItemTitleIDs" => out.title_ids.push((key, data)),
            "mediaItemUserData" => out.user_data.push((key, data)),
            _ => {}
        }
    }
    Ok(out)
}

/// Reads the relevant djay Pro collections from `MediaLibrary.db` (or a `.djayMediaLibrary`
/// package containing it) strictly read-only.
pub fn read_djay_database(path: &Path) -> std::result::Result<DjayRawDatabase, String> {
    let db_path = resolve_database_path(path).ok_or_else(|| {
        "Could not find MediaLibrary.db inside that djay Pro library.".to_string()
    })?;
    let conn = open_read_only(&db_path)
        .map_err(|e| format!("Could not open djay Pro library: {e}"))?;
    match query_rows(&conn) {
        Ok(raw) => Ok(raw),
        Err(rusqlite::Error::QueryReturnedNoRows) => {
            Err("That database does not look like a djay Pro MediaLibrary.db.".to_string())
        }
        Err(_) => {
            // Retry with immutable URI in case the normal connection hit a WAL lock mid-query.
            let encoded = db_path
                .to_string_lossy()
                .replace('%', "%25")
                .replace('?', "%3F")
                .replace('#', "%23");
            let uri = format!("file:{encoded}?mode=ro&immutable=1");
            let fallback = Connection::open_with_flags(
                uri,
                OpenFlags::SQLITE_OPEN_READ_ONLY
                    | OpenFlags::SQLITE_OPEN_URI
                    | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )
            .map_err(|e| format!("Could not read djay Pro library: {e}"))?;
            query_rows(&fallback).map_err(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => {
                    "That database does not look like a djay Pro MediaLibrary.db.".to_string()
                }
                other => format!("Could not read djay Pro library: {other}"),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_collections_from_bundle_dir_and_direct_db() {
        let dir = std::env::temp_dir().join(format!(
            "playhead-djay-core-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let bundle = dir.join("djay Media Library.djayMediaLibrary");
        std::fs::create_dir_all(&bundle).unwrap();
        let db_path = bundle.join("MediaLibrary.db");
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute(
                "CREATE TABLE database2 (rowid INTEGER PRIMARY KEY, collection TEXT, key TEXT, data BLOB)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO database2 (collection, key, data) VALUES (?1, ?2, ?3)",
                rusqlite::params!["mediaItemUserData", "k1", b"TSAF".as_slice()],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO database2 (collection, key, data) VALUES (?1, ?2, ?3)",
                rusqlite::params!["localMediaItemLocations", "k1", b"TSAF".as_slice()],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO database2 (collection, key, data) VALUES (?1, ?2, ?3)",
                rusqlite::params!["otherCollection", "k1", b"ignored".as_slice()],
            )
            .unwrap();
        }

        assert!(is_djay_library_path(&bundle));
        assert!(is_djay_library_path(&db_path));

        let from_bundle = read_djay_database(&bundle).unwrap();
        assert_eq!(from_bundle.user_data.len(), 1);
        assert_eq!(from_bundle.locations.len(), 1);
        assert!(from_bundle.title_ids.is_empty());

        let from_file = read_djay_database(&db_path).unwrap();
        assert_eq!(from_file.user_data[0].0, "k1");

        std::fs::remove_dir_all(dir).unwrap();
    }
}
