//! The cover image beside an audio file (cover.jpg, folder.jpg, front.png…), used when the file
//! carries no artwork of its own.

use std::fs;
use std::path::{Path, PathBuf};

/// Names in the order they win when a folder has more than one.
const NAMES: &[&str] = &["cover", "folder", "front", "album", "albumart"];
const EXTENSIONS: &[&str] = &["jpg", "jpeg", "png"];

/// The bytes of the best-named cover image in `audio`'s folder, if there is one.
pub fn read_beside(audio: &Path) -> Option<Vec<u8>> {
    fs::read(find_beside(audio)?).ok()
}

fn find_beside(audio: &Path) -> Option<PathBuf> {
    let mut best: Option<(usize, PathBuf)> = None;
    for entry in fs::read_dir(audio.parent()?).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let Some((stem, extension)) = name.rsplit_once('.') else {
            continue;
        };
        if !EXTENSIONS.contains(&extension) {
            continue;
        }
        let Some(rank) = NAMES.iter().position(|n| *n == stem) else {
            continue;
        };
        if best.as_ref().is_none_or(|(b, _)| rank < *b) {
            best = Some((rank, entry.path()));
        }
    }
    best.map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_cover_over_folder_and_ignores_other_images() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("Folder.JPG"), b"folder").unwrap();
        fs::write(dir.path().join("cover.png"), b"cover").unwrap();
        fs::write(dir.path().join("scan.jpg"), b"scan").unwrap();
        let audio = dir.path().join("01.flac");
        assert_eq!(read_beside(&audio).unwrap(), b"cover");
        fs::remove_file(dir.path().join("cover.png")).unwrap();
        assert_eq!(read_beside(&audio).unwrap(), b"folder");
    }

    #[test]
    fn nothing_when_no_cover_is_there() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("booklet.jpg"), b"x").unwrap();
        assert!(read_beside(&dir.path().join("01.flac")).is_none());
    }
}
