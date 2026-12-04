use std::collections::{HashMap, HashSet};

use super::ScannedFolder;
use crate::actions::{remove_tracks, Change};
use crate::records::{LibraryTrack, SelectedSource, SourceType};
use crate::shell::{LibraryShell, ShellKey};

/// What to write after a scan: tracks to upsert, tracks to delete, and shell keys.
pub struct MergedScan {
    pub upserts: Vec<LibraryTrack>,
    pub deletes: Vec<String>,
    pub change: Change,
}

/// Puts a finished scan into the library: replaces the folder, keeps analysed BPMs, and drops
/// tracks that vanished from it. `previous` holds the folder's stored tracks before the scan.
pub fn merge_scanned_folder(
    shell: &mut LibraryShell,
    scanned: ScannedFolder,
    previous: &HashMap<String, LibraryTrack>,
    select: bool,
) -> MergedScan {
    let ScannedFolder { mut folder, tracks } = scanned;
    let new_ids: HashSet<String> = folder.track_ids.iter().cloned().collect();
    let old_ids: Vec<String> = shell
        .folder(&folder.id)
        .map(|f| f.track_ids.clone())
        .unwrap_or_default();
    let mut ordered: Vec<String> = old_ids
        .iter()
        .filter(|id| new_ids.contains(*id))
        .cloned()
        .collect();
    let mut seen: HashSet<String> = ordered.iter().cloned().collect();
    for id in &folder.track_ids {
        if seen.insert(id.clone()) {
            ordered.push(id.clone());
        }
    }
    folder.track_ids = ordered;

    let upserts: Vec<LibraryTrack> = tracks
        .into_iter()
        .filter_map(|mut track| {
            if let Some(existing) = previous.get(&track.id) {
                if track.bpm.is_none() && existing.bpm_source.as_deref() == Some("analysis") {
                    track.bpm = existing.bpm;
                    track.bpm_source = Some("analysis".into());
                }
                if existing == &track {
                    return None;
                }
            }
            Some(track)
        })
        .collect();

    let other_ids: HashSet<&String> = shell
        .folders
        .iter()
        .filter(|f| f.id != folder.id)
        .flat_map(|f| f.track_ids.iter())
        .collect();
    let deletes: Vec<String> = previous
        .keys()
        .chain(old_ids.iter())
        .filter(|id| !new_ids.contains(*id) && !other_ids.contains(id))
        .cloned()
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    let folder_id = folder.id.clone();
    match shell.folders.iter_mut().find(|f| f.id == folder_id) {
        Some(slot) => *slot = folder,
        None => shell.folders.push(folder),
    }
    let mut change = Change::keys(&[ShellKey::Folders]);
    if !deletes.is_empty() {
        change.keys = remove_tracks(shell, &deletes).keys;
    }
    if select {
        shell.selected_source = Some(SelectedSource::new(SourceType::Folder, Some(folder_id)));
        change.keys.push(ShellKey::SelectedSource);
    }
    MergedScan {
        upserts,
        deletes,
        change,
    }
}
