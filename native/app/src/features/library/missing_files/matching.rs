//! Finding where missing files went: every file under a chosen folder, indexed by name, and
//! each missing track matched to the file with its name, preferring one in a folder of the
//! same name as before.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(super) fn is_remote_path(path: &str) -> bool {
    path.starts_with("http://")
        || path.starts_with("https://")
        || path.starts_with("smb://")
        || path.starts_with("soundcloud:")
}

/// Recursively collects all file paths under `root`, indexed by lowercased filename.
fn index_folder_files(root: &Path) -> HashMap<String, Vec<PathBuf>> {
    let mut map: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let name_lossy = file_name.to_string_lossy();
            if name_lossy.starts_with('.') || name_lossy == "__MACOSX" {
                continue;
            }
            let path = entry.path();
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                stack.push(path);
            } else if ft.is_file() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    map.entry(name.to_ascii_lowercase()).or_default().push(path);
                }
            }
        }
    }
    map
}

/// Matches missing tracks against files found in `root`, preferring a candidate whose parent
/// folder name matches the original parent folder name when multiple files share a filename.
pub(super) fn match_missing_in_folder(
    missing: &[(String, String)],
    root: &Path,
) -> Vec<(String, String)> {
    let index = index_folder_files(root);
    let mut matched = Vec::new();
    for (id, old_path) in missing {
        let old = Path::new(old_path);
        let Some(name) = old
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_ascii_lowercase)
        else {
            continue;
        };
        let Some(candidates) = index.get(&name) else {
            continue;
        };
        let old_parent = old
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(str::to_ascii_lowercase);
        let chosen = candidates
            .iter()
            .find(|cand| {
                old_parent.is_some()
                    && cand
                        .parent()
                        .and_then(|p| p.file_name())
                        .and_then(|n| n.to_str())
                        .map(str::to_ascii_lowercase)
                        == old_parent
            })
            .or_else(|| candidates.first());
        if let Some(new_path) = chosen {
            matched.push((id.clone(), new_path.to_string_lossy().into_owned()));
        }
    }
    matched
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_by_name_preferring_the_same_folder_name() {
        let root = std::env::temp_dir().join(format!("playhead-relink-{}", std::process::id()));
        for folder in ["Other", "Album"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            std::fs::write(root.join(folder).join("01 Song.flac"), b"").unwrap();
        }
        let missing = vec![(
            "t1".to_string(),
            "/old/place/Album/01 song.flac".to_string(),
        )];
        let matched = match_missing_in_folder(&missing, &root);
        std::fs::remove_dir_all(&root).ok();
        assert_eq!(matched.len(), 1);
        assert!(matched[0].1.ends_with("Album/01 Song.flac"), "{matched:?}");
        assert!(is_remote_path("https://example.com/a.mp3"));
    }
}
