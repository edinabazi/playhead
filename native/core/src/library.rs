//! SQLite persistence for the library. Tracks are stored one row each so a save writes only the
//! tracks that changed; everything else in `LibraryState` is a handful of small JSON documents.
//! Values are opaque JSON text produced by the app, assembled back into one JSON document on load.

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::Result;

const SCHEMA_VERSION: &str = "1";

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

impl LibraryDb {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let connection = Connection::open(path)?;
        connection.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA temp_store = MEMORY;
             CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS tracks (id TEXT PRIMARY KEY, json TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS state (key TEXT PRIMARY KEY, json TEXT NOT NULL);",
        )?;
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

    pub fn track_count(&self) -> Result<u64> {
        Ok(self.connection.query_row("SELECT COUNT(*) FROM tracks", [], |row| row.get::<_, i64>(0))? as u64)
    }

    /// Returns the stored state as one JSON object (`tracks` keeps insertion order).
    pub fn load_json(&self) -> Result<String> {
        let mut json = String::with_capacity(1 << 20);
        json.push_str("{\"tracks\":{");
        let mut statement = self.connection.prepare("SELECT id, json FROM tracks ORDER BY rowid")?;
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
        let mut statement = self.connection.prepare("SELECT key, json FROM state ORDER BY key")?;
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

    pub fn apply(&mut self, patch: &LibraryPatch) -> Result<()> {
        let transaction = self.connection.transaction()?;
        if patch.replace_tracks {
            transaction.execute("DELETE FROM tracks", [])?;
        }
        {
            let mut upsert = transaction.prepare_cached(
                "INSERT INTO tracks (id, json) VALUES (?1, ?2)
                 ON CONFLICT(id) DO UPDATE SET json = excluded.json",
            )?;
            for (id, json) in &patch.upserts {
                upsert.execute(params![id, json])?;
            }
            let mut delete = transaction.prepare_cached("DELETE FROM tracks WHERE id = ?1")?;
            for id in &patch.deletes {
                delete.execute(params![id])?;
            }
            let mut state = transaction.prepare_cached(
                "INSERT INTO state (key, json) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET json = excluded.json",
            )?;
            for (key, json) in &patch.state {
                if key != "tracks" {
                    state.execute(params![key, json])?;
                }
            }
        }
        if patch.replace_tracks {
            transaction.execute(
                "INSERT INTO meta (key, value) VALUES ('schema', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![SCHEMA_VERSION],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Writes a consistent copy of the database to `path` (for backups).
    pub fn backup_to(&self, path: &Path) -> Result<()> {
        let _ = std::fs::remove_file(path);
        self.connection.execute("VACUUM INTO ?1", params![path.to_string_lossy()])?;
        Ok(())
    }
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
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let path = dir.join("library.sqlite");
        (LibraryDb::open(&path).unwrap(), dir)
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
            state: vec![("folders".into(), "[]".into()), ("selectedSource".into(), "null".into())],
            ..LibraryPatch::default()
        })
        .unwrap();
        assert!(db.is_initialized().unwrap());
        db.apply(&LibraryPatch {
            upserts: vec![("b".into(), r#"{"id":"b","title":"B2"}"#.into()), ("c".into(), r#"{"id":"c"}"#.into())],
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
}
