//! What a scan reads, from Settings › Library: which formats, which folder names to skip, and
//! whether a cover image beside the files stands in for missing artwork.

use crate::settings::LibrarySettings;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScanOptions {
    /// Lower-case with the dot (".mp3").
    pub extensions: Vec<String>,
    /// Folder names never read, in any case.
    pub ignored_folders: Vec<String>,
    pub folder_artwork: bool,
}

impl ScanOptions {
    pub fn from_settings(library: &LibrarySettings) -> Self {
        Self {
            extensions: library.enabled_audio_extensions.clone(),
            ignored_folders: library.ignored_folders.clone(),
            folder_artwork: library.folder_artwork,
        }
    }

    /// Every given format, nothing skipped, folder artwork on: a network share's sync.
    pub fn formats(extensions: &[String]) -> Self {
        Self {
            extensions: extensions.to_vec(),
            ignored_folders: Vec::new(),
            folder_artwork: true,
        }
    }
}
