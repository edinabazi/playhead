//! How the library dialogs show where a file lives: its folder, shortened from the left so the
//! part that tells folders apart stays visible, and whether it sits on a drive that isn't
//! connected right now.

use std::path::{Component, Path};

/// Folders kept at the end of a shortened path.
const KEPT: usize = 3;

/// The folder holding `path`, with the home folder as `~` and only its last few folders.
pub fn short_folder(path: &str) -> String {
    let parent = Path::new(path).parent().unwrap_or(Path::new(""));
    let mut shown = parent.to_string_lossy().into_owned();
    if let Some(home) = std::env::var_os("HOME").map(|home| home.to_string_lossy().into_owned()) {
        if !home.is_empty() && shown.starts_with(&home) {
            shown = format!("~{}", &shown[home.len()..]);
        }
    }
    let parts: Vec<&str> = shown
        .split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() > KEPT + 1 {
        format!("…/{}", parts[parts.len() - KEPT..].join("/"))
    } else {
        shown
    }
}

/// The file's name.
pub fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

/// The name of the drive `path` is on when that drive isn't mounted: an external volume on
/// macOS (`/Volumes/Name/…`), or a drive letter on Windows. `None` for anything that is there.
pub fn offline_volume(path: &str) -> Option<String> {
    let path = Path::new(path);
    let mut components = path.components();
    let root = match (components.next()?, components.next()?) {
        (Component::RootDir, Component::Normal(first)) if first == "Volumes" => {
            let name = components.next()?.as_os_str();
            (
                Path::new("/Volumes").join(name),
                name.to_string_lossy().into_owned(),
            )
        }
        (Component::Prefix(prefix), Component::RootDir) => {
            let drive = prefix.as_os_str().to_string_lossy().into_owned();
            (Path::new(&format!("{drive}\\")).to_path_buf(), drive)
        }
        _ => return None,
    };
    (!root.0.exists()).then_some(root.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_folders_keep_their_last_three_names() {
        assert_eq!(
            short_folder("/Volumes/Music/Archive/Artist/Album/Disc 1/01.flac"),
            "…/Artist/Album/Disc 1"
        );
        assert_eq!(short_folder("/Music/Album/01.flac"), "/Music/Album");
        assert_eq!(file_name("/Music/Album/01 Song.flac"), "01 Song.flac");
    }

    #[test]
    fn only_unmounted_volumes_are_offline() {
        assert_eq!(
            offline_volume("/Volumes/Playhead Test Drive That Is Not There/a.flac").as_deref(),
            Some("Playhead Test Drive That Is Not There")
        );
        assert_eq!(offline_volume("/Users/someone/Music/a.flac"), None);
        assert_eq!(offline_volume("/tmp/a.flac"), None);
    }
}
