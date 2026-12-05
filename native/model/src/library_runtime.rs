//! `library-runtime.json`: the selected source and the session (queue, active track, positions,
//! panel state), which Electron keeps beside the database and prefers over the copy inside it
//! (`readLibraryRuntimeState` and `writeLibraryRuntimeValues` in `store.ts`). Both apps write it
//! so either one picks up where the other left off.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::records::{SelectedSource, SourceType};
use crate::settings::SessionSettings;
use crate::shell::LibraryShell;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Written<'a> {
    selected_source: &'a Option<SelectedSource>,
    session: &'a SessionSettings,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Read {
    #[serde(default, deserialize_with = "crate::records::lenient_selected_source")]
    selected_source: Option<SelectedSource>,
    session: Option<SessionSettings>,
}

/// Applies the file over the shell's stored copy, as Electron does on load. Returns false when
/// there is no usable file (missing, unreadable, or without a session).
pub fn apply(path: &Path, shell: &mut LibraryShell) -> bool {
    let Some(read) = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Read>(&text).ok())
    else {
        return false;
    };
    let Some(session) = read.session else {
        return false;
    };
    shell.settings.session = session;
    shell.selected_source = read.selected_source;
    if !shell.settings.library.show_subfolders {
        if let Some(source) = shell.selected_source.as_mut() {
            if source.kind == SourceType::Folder {
                source.path = None;
            }
        }
    }
    true
}

/// Writes the file the way Electron does: compact JSON and a newline, replaced atomically.
pub fn write(path: &Path, shell: &LibraryShell) -> crate::Result<()> {
    let mut json = serde_json::to_vec(&Written {
        selected_source: &shell.selected_source,
        session: &shell.settings.session,
    })?;
    json.push(b'\n');
    playhead_core::artwork::write_atomically(path, &json)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_overrides_the_stored_session() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library-runtime.json");
        let mut shell = LibraryShell::default();
        assert!(!apply(&path, &mut shell));
        shell.settings.session.active_track_id = Some("t1".into());
        shell.selected_source = Some(SelectedSource::new(SourceType::Playlist, Some("p".into())));
        write(&path, &shell).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("{\"selectedSource\":") && text.ends_with("}\n"));

        let mut other = LibraryShell::default();
        assert!(apply(&path, &mut other));
        assert_eq!(
            other.settings.session.active_track_id.as_deref(),
            Some("t1")
        );
        assert_eq!(other.selected_source, shell.selected_source);
    }

    #[test]
    fn a_file_without_a_session_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library-runtime.json");
        std::fs::write(&path, "{\"volume\":0.5}").unwrap();
        let mut shell = LibraryShell::default();
        shell.settings.session.active_track_id = Some("kept".into());
        assert!(!apply(&path, &mut shell));
        assert_eq!(
            shell.settings.session.active_track_id.as_deref(),
            Some("kept")
        );
    }
}
