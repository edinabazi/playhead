//! The four kinds of listener onboarding asks about, and the defaults each one sets. Picking
//! several combines them; where two disagree, the more particular one wins (a DJ's folders over
//! artist and album, untouched sound over volume levelling).

use crate::settings::{AppSettings, KeyNotation, LibraryMode, PlayerTools};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Listener {
    Casual,
    Audiophile,
    Dj,
    Collector,
}

impl Listener {
    pub const ALL: [Self; 4] = [Self::Casual, Self::Audiophile, Self::Dj, Self::Collector];

    pub fn id(self) -> &'static str {
        match self {
            Self::Casual => "casual",
            Self::Audiophile => "audiophile",
            Self::Dj => "dj",
            Self::Collector => "collector",
        }
    }
}

/// The list columns a DJ wants beside the title.
const DJ_COLUMNS: [&str; 2] = ["bpm", "key"];

/// Sets the defaults for `picked` on top of `settings`. With nothing picked it changes nothing.
pub fn apply(picked: &[Listener], settings: &mut AppSettings) {
    let has = |listener| picked.contains(&listener);
    if picked.is_empty() {
        return;
    }
    settings.library.mode = if has(Listener::Dj) || has(Listener::Collector) {
        LibraryMode::Folder
    } else {
        LibraryMode::Library
    };
    if has(Listener::Casual) {
        settings.playback.normalize_volume = true;
        settings.general.menu_bar_icon = true;
    }
    if has(Listener::Audiophile) {
        settings.playback.normalize_volume = false;
        settings.playback.exclusive_mode = true;
        settings.playback.auto_sample_rate = true;
        // The Levels button is there for them, but nothing opens by itself.
        settings.appearance.tools = PlayerTools {
            level_meters: true,
            ..settings.appearance.tools
        };
    }
    if has(Listener::Dj) {
        settings.dj.tools = true;
        settings.dj.key_notation = KeyNotation::Camelot;
        let columns = &mut settings.session.track_list.columns;
        for column in DJ_COLUMNS {
            if !columns.iter().any(|c| c == column) {
                // Before the duration, where a DJ reads them with the title.
                let at = columns.iter().position(|c| c == "duration").unwrap_or(columns.len());
                columns.insert(at, column.to_string());
            }
        }
    }
    if has(Listener::Collector) {
        settings.library.show_subfolders = true;
        settings.library.folder_artwork = true;
        settings.library.rescan_on_launch = true;
    }
}

/// Sets `picked` over `base`: every setting a listener type touches goes back to `base` first, so
/// going back and changing the picks undoes the old ones. Everything else in `settings` stays.
pub fn reapply(base: &AppSettings, picked: &[Listener], settings: &mut AppSettings) {
    settings.library.mode = base.library.mode;
    settings.library.show_subfolders = base.library.show_subfolders;
    settings.library.folder_artwork = base.library.folder_artwork;
    settings.library.rescan_on_launch = base.library.rescan_on_launch;
    settings.playback.normalize_volume = base.playback.normalize_volume;
    settings.playback.exclusive_mode = base.playback.exclusive_mode;
    settings.playback.auto_sample_rate = base.playback.auto_sample_rate;
    settings.general.menu_bar_icon = base.general.menu_bar_icon;
    settings.appearance.tools = base.appearance.tools;
    settings.session.level_meters.open = base.session.level_meters.open;
    settings.dj.tools = base.dj.tools;
    settings.dj.key_notation = base.dj.key_notation;
    settings.session.track_list.columns = base.session.track_list.columns.clone();
    apply(picked, settings);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_picked_changes_nothing() {
        let mut settings = AppSettings::default();
        apply(&[], &mut settings);
        assert_eq!(settings, AppSettings::default());
    }

    #[test]
    fn a_casual_listener_gets_artists_and_albums_and_levelled_volume() {
        let mut settings = AppSettings::default();
        apply(&[Listener::Casual], &mut settings);
        assert_eq!(settings.library.mode, LibraryMode::Library);
        assert!(settings.playback.normalize_volume);
        assert!(settings.general.menu_bar_icon);
    }

    #[test]
    fn an_audiophile_leaves_the_signal_alone_even_with_casual_picked() {
        let mut settings = AppSettings::default();
        apply(&[Listener::Casual, Listener::Audiophile], &mut settings);
        assert!(!settings.playback.normalize_volume);
        assert!(settings.playback.exclusive_mode && settings.playback.auto_sample_rate);
        assert!(settings.appearance.tools.level_meters && !settings.level_meters_shown());
    }

    #[test]
    fn a_dj_gets_folders_keys_and_the_bpm_and_key_columns_once() {
        let mut settings = AppSettings::default();
        settings.session.track_list.columns = ["title", "artist", "key", "duration"].map(String::from).to_vec();
        apply(&[Listener::Dj], &mut settings);
        assert_eq!(settings.library.mode, LibraryMode::Folder);
        assert!(settings.dj.tools);
        assert_eq!(settings.dj.key_notation, KeyNotation::Camelot);
        assert_eq!(settings.session.track_list.columns, ["title", "artist", "key", "bpm", "duration"]);
    }

    #[test]
    fn reapplying_undoes_types_that_were_unpicked() {
        let base = AppSettings::default();
        let mut settings = base.clone();
        reapply(&base, &[Listener::Dj, Listener::Audiophile], &mut settings);
        settings.library.watch_folders = !base.library.watch_folders;
        reapply(&base, &[Listener::Casual], &mut settings);
        assert_eq!(settings.dj.key_notation, base.dj.key_notation);
        assert!(!settings.playback.exclusive_mode);
        assert_eq!(settings.library.mode, LibraryMode::Library);
        assert_eq!(settings.library.watch_folders, !base.library.watch_folders);
    }

    #[test]
    fn a_collector_gets_folders_with_subfolders_and_artwork() {
        let mut settings = AppSettings::default();
        apply(&[Listener::Collector], &mut settings);
        assert_eq!(settings.library.mode, LibraryMode::Folder);
        assert!(settings.library.show_subfolders && settings.library.folder_artwork);
        assert!(settings.library.rescan_on_launch);
    }
}
