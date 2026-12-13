//! One-time import for listeners who skipped Electron 0.4 or used its JSON fallback.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use playhead_core::library::LibraryPatch;
use serde::Deserialize;
use serde_json::Value;

use super::Store;
use crate::backup::{self, ImportedBackup};
use crate::records::LibraryTrack;
use crate::Result;

impl Store {
    /// Run on the main connection before loading the shell or deciding which onboarding to show.
    pub fn import_legacy_library(&mut self, root: &Path) -> Result<()> {
        if !self.db.can_import_legacy_library()? {
            return Ok(());
        }

        let mut failure = None;
        for name in ["library.json", "library.json.bak"] {
            let Some(bytes) = read_optional(&root.join(name))? else {
                continue;
            };
            let library = match parse_library(&bytes, root) {
                Ok(library) => library,
                Err(error) => {
                    log::warn!("Could not import {name}: {error}");
                    failure = Some(error);
                    continue;
                }
            };

            // Preserve both Electron files, even when the primary was corrupt. Never overwrite
            // an earlier recovery copy if the transaction failed and this launch is retrying.
            let snapshot = root.join(format!("library-before-1.0-{}.json", uuid::Uuid::new_v4()));
            playhead_core::artwork::write_atomically(&snapshot, &bytes)?;
            // The schema marker, tracks and collection indexes commit together. Move the
            // track JSON into the patch to avoid cloning a large library on startup.
            return Ok(self.db.apply(&LibraryPatch {
                replace_tracks: true,
                state: library.state()?,
                upserts: library.tracks,
                deletes: Vec::new(),
            })?);
        }
        // A broken legacy library must be visible as a load error, never a fresh install.
        failure.map_or(Ok(()), Err)
    }
}

fn read_optional(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Analysis {
    track_id: String,
    bpm: f64,
}

fn parse_library(bytes: &[u8], root: &Path) -> Result<ImportedBackup> {
    let mut value: Value = serde_json::from_slice(bytes)?;
    let tracks = value
        .get_mut("tracks")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Missing Electron track map"))?;
    for (id, track) in tracks.iter() {
        if LibraryTrack::deserialize(track)?.id != *id {
            return Err(
                io::Error::new(ErrorKind::InvalidData, "Mismatched Electron track ID").into(),
            );
        }
    }

    // Electron appended BPM measurements between full saves. Like its reader, ignore
    // incomplete lines and removed tracks and let the last valid measurement win.
    if let Some(journal) = read_optional(&root.join("track-analysis.jsonl"))? {
        for line in journal.split(|byte| *byte == b'\n') {
            let Ok(entry) = serde_json::from_slice::<Analysis>(line) else {
                continue;
            };
            if entry.bpm > 0.0 {
                if let Some(track) = tracks.get_mut(&entry.track_id) {
                    track["bpm"] = entry.bpm.into();
                    track["bpmSource"] = "analysis".into();
                }
            }
        }
    }
    backup::parse_value(value)
}
