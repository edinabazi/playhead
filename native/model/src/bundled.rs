//! Copies of Playhead that come with something else, such as the Mandara desktop. Whoever starts
//! one sets `PLAYHEAD_BUNDLED=1`. The people using it didn't choose Playhead's defaults by
//! downloading it, so it shares no usage data until they turn that on in Settings.

use crate::error::Result;
use crate::shell::{LibraryShell, ShellKey};
use crate::store::Store;

/// Set, to anything but nothing, by what starts a bundled copy.
pub const BUNDLED_ENV: &str = "PLAYHEAD_BUNDLED";

pub fn is_bundled() -> bool {
    std::env::var_os(BUNDLED_ENV).is_some_and(|value| !value.is_empty())
}

/// Turns usage data off on a bundled copy's first launch. It is saved at once, so it stays off
/// when the copy is later started without the variable. Settings that were saved before, by an
/// earlier Playhead on this computer, are left as they are.
pub fn start(store: &mut Store, shell: &mut LibraryShell, bundled: bool) -> Result<()> {
    if bundled && !store.has(ShellKey::Settings)? {
        shell.settings.telemetry.enabled = false;
        store.save(shell, &[ShellKey::Settings])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Opens the library at `path` as the app does, and says whether it shares usage data.
    fn launch(path: &std::path::Path, bundled: bool) -> (Store, LibraryShell) {
        let mut store = Store::open(path).unwrap();
        let mut shell = store.load_shell().unwrap();
        start(&mut store, &mut shell, bundled).unwrap();
        (store, shell)
    }

    fn shares(shell: &LibraryShell) -> bool {
        shell.settings.telemetry.enabled
    }

    #[test]
    fn a_bundled_copy_shares_nothing_until_asked_to() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        let (_, shell) = launch(&path, true);
        assert!(!shares(&shell));
        // Started another way, before anything else was saved.
        let (mut store, mut shell) = launch(&path, false);
        assert!(!shares(&shell));

        shell.settings.telemetry.enabled = true;
        store.save(&shell, &[ShellKey::Settings]).unwrap();
        drop(store);
        let (_, shell) = launch(&path, true);
        assert!(shares(&shell));
    }

    #[test]
    fn other_copies_and_saved_settings_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        let (mut store, shell) = launch(&path, false);
        assert!(shares(&shell));
        assert!(!store.has(ShellKey::Settings).unwrap());
        store.save(&shell, &[ShellKey::Settings]).unwrap();
        drop(store);
        let (_, shell) = launch(&path, true);
        assert!(shares(&shell));
    }
}
