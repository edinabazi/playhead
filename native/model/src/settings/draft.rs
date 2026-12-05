//! The Settings dialog's model (`SettingsDialog.tsx`, `settings-config.ts`): its categories,
//! the edited copy of the settings that only applies on Save, and the fixed lists it shows.

use super::{AppSettings, AppearanceSettings, LibrarySettings, PlaybackSettings, ToggleSettings};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsCategory {
    Library,
    Playback,
    Appearance,
    Shortcuts,
    Integrations,
    Advanced,
}

impl SettingsCategory {
    pub const ALL: [Self; 6] = [
        Self::Library,
        Self::Playback,
        Self::Appearance,
        Self::Shortcuts,
        Self::Integrations,
        Self::Advanced,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Library => "Library",
            Self::Playback => "Playback",
            Self::Appearance => "Appearance",
            Self::Shortcuts => "Shortcuts",
            Self::Integrations => "Integrations",
            Self::Advanced => "Advanced",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Library => "Folder scanning and file visibility.",
            Self::Playback => "How the keyboard moves through a track.",
            Self::Appearance => "Theme, transparency, motion and the player's tools.",
            Self::Shortcuts => "The keyboard controls you have now.",
            Self::Integrations => "Connected music services.",
            Self::Advanced => "Maintenance, backups and diagnostics.",
        }
    }
}

/// The formats the File formats card lists, in its order.
pub const FILE_FORMATS: [(&str, &str); 11] = [
    (".mp3", "MP3"),
    (".flac", "FLAC"),
    (".wav", "WAV"),
    (".aiff", "AIFF"),
    (".aif", "AIF"),
    (".m4a", "M4A"),
    (".ogg", "OGG"),
    (".opus", "OPUS"),
    (".aac", "AAC"),
    (".dsf", "DSF"),
    (".dff", "DFF"),
];

pub const SEEK_STEPS: [(&str, f64); 4] = [("5s", 5.0), ("10s", 10.0), ("15s", 15.0), ("30s", 30.0)];
pub const VOLUME_STEPS: [(&str, f64); 3] = [("2%", 2.0), ("5%", 5.0), ("10%", 10.0)];
pub const CROSSFADE_STEPS: [(&str, f64); 5] = [
    ("Off", 0.0),
    ("2s", 2.0),
    ("4s", 4.0),
    ("6s", 6.0),
    ("8s", 8.0),
];
pub const TRANSPARENCY_RANGE: (f64, f64) = (45.0, 100.0);

/// The settings as edited in the dialog. Each pane saves its own part.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsDraft {
    pub library: LibrarySettings,
    pub playback: PlaybackSettings,
    pub appearance: AppearanceSettings,
    pub telemetry: ToggleSettings,
}

impl SettingsDraft {
    pub fn new(saved: &AppSettings) -> Self {
        let mut library = saved.library.clone();
        // Folder watching is always on; the dialog no longer offers a switch for it.
        library.watch_folders = true;
        Self {
            library,
            playback: saved.playback.clone(),
            appearance: saved.appearance.clone(),
            telemetry: saved.telemetry.clone(),
        }
    }

    pub fn library_changed(&self, saved: &AppSettings) -> bool {
        let (draft, saved) = (&self.library, &saved.library);
        draft.mode != saved.mode
            || draft.rescan_on_launch != saved.rescan_on_launch
            || draft.show_subfolders != saved.show_subfolders
            || draft.enabled_audio_extensions != saved.enabled_audio_extensions
    }

    pub fn playback_changed(&self, saved: &AppSettings) -> bool {
        let (draft, saved) = (&self.playback, &saved.playback);
        draft.seek_step_seconds != saved.seek_step_seconds
            || draft.volume_step_percent != saved.volume_step_percent
            || draft.normalize_volume != saved.normalize_volume
            || draft.remember_track_positions != saved.remember_track_positions
            || draft.restore_last_session != saved.restore_last_session
            || draft.skip_unavailable_tracks != saved.skip_unavailable_tracks
            || draft.crossfade_seconds != saved.crossfade_seconds
            || draft.exclusive_mode != saved.exclusive_mode
            || draft.auto_sample_rate != saved.auto_sample_rate
            || draft.memory_play != saved.memory_play
            || draft.dop_output != saved.dop_output
            || draft.resampler_quality != saved.resampler_quality
            || draft.replay_gain_mode != saved.replay_gain_mode
            || draft.auto_pause_on_disconnect != saved.auto_pause_on_disconnect
    }

    pub fn appearance_changed(&self, saved: &AppSettings) -> bool {
        let (draft, saved) = (&self.appearance, &saved.appearance);
        draft.app_transparency != saved.app_transparency
            || draft.reduce_motion != saved.reduce_motion
            || draft.theme != saved.theme
            || draft.tools != saved.tools
    }

    pub fn telemetry_changed(&self, saved: &AppSettings) -> bool {
        self.telemetry.enabled != saved.telemetry.enabled
    }

    /// Escape and a click outside close the dialog only when nothing is unsaved.
    pub fn any_changed(&self, saved: &AppSettings) -> bool {
        self.library_changed(saved)
            || self.playback_changed(saved)
            || self.appearance_changed(saved)
            || self.telemetry_changed(saved)
    }

    /// Turns a format on or off, keeping the card's order; the last one stays on.
    pub fn toggle_extension(&mut self, extension: &str) {
        let enabled = &self.library.enabled_audio_extensions;
        let on = enabled.iter().any(|value| value == extension);
        if on && enabled.len() == 1 {
            return;
        }
        let keep = |candidate: &str| {
            if candidate == extension {
                !on
            } else {
                enabled.iter().any(|value| value == candidate)
            }
        };
        self.library.enabled_audio_extensions = FILE_FORMATS
            .iter()
            .filter(|(candidate, _)| keep(candidate))
            .map(|(candidate, _)| candidate.to_string())
            .collect();
    }

    pub fn reset_library(&mut self, saved: &AppSettings) {
        self.library = Self::new(saved).library;
    }

    pub fn reset_playback(&mut self, saved: &AppSettings) {
        self.playback = saved.playback.clone();
    }

    pub fn reset_appearance(&mut self, saved: &AppSettings) {
        self.appearance = saved.appearance.clone();
    }

    pub fn reset_telemetry(&mut self, saved: &AppSettings) {
        self.telemetry = saved.telemetry.clone();
    }

    pub fn apply_library(&self, settings: &mut AppSettings) {
        settings.library = self.library.clone();
    }

    /// Only the fields the Playback pane edits; the Sound panel owns the rest.
    pub fn apply_playback(&self, settings: &mut AppSettings) {
        let (draft, saved) = (&self.playback, &mut settings.playback);
        saved.seek_step_seconds = draft.seek_step_seconds;
        saved.volume_step_percent = draft.volume_step_percent;
        saved.normalize_volume = draft.normalize_volume;
        saved.remember_track_positions = draft.remember_track_positions;
        saved.restore_last_session = draft.restore_last_session;
        saved.skip_unavailable_tracks = draft.skip_unavailable_tracks;
        saved.crossfade_seconds = draft.crossfade_seconds;
        saved.exclusive_mode = draft.exclusive_mode;
        saved.auto_sample_rate = draft.auto_sample_rate;
        saved.memory_play = draft.memory_play;
        saved.dop_output = draft.dop_output;
        saved.resampler_quality = draft.resampler_quality;
        saved.replay_gain_mode = draft.replay_gain_mode;
        saved.auto_pause_on_disconnect = draft.auto_pause_on_disconnect;
        if !draft.remember_track_positions {
            settings.session.track_positions.clear();
        }
    }

    pub fn apply_appearance(&self, settings: &mut AppSettings) {
        settings.appearance = self.appearance.clone();
    }

    pub fn apply_telemetry(&self, settings: &mut AppSettings) {
        settings.telemetry = self.telemetry.clone();
    }
}

/// The footer's status line.
pub fn footer_status(pane: &str, changed: bool) -> String {
    if changed {
        "Changes will apply after saving.".into()
    } else {
        format!("{pane} settings are up to date.")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShortcutRow {
    pub action: &'static str,
    /// Alternatives, each a combo of keys separated by spaces ("⌘ K", "Shift Drag").
    pub keys: Vec<String>,
    pub detail: Option<String>,
}

fn number(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// The Shortcuts pane, with the saved seek and volume steps in its details.
pub fn shortcuts(playback: &PlaybackSettings, modifier: &str) -> Vec<ShortcutRow> {
    let seek = format!(
        "{} seconds, or {} with Shift",
        number(playback.seek_step_seconds),
        number(playback.seek_step_seconds * 2.0)
    );
    let volume = format!(
        "{}%, or {}% with Shift",
        number(playback.volume_step_percent),
        number(playback.volume_step_percent * 2.0)
    );
    let row = |action, keys: &[&str], detail: Option<String>| ShortcutRow {
        action,
        keys: keys.iter().map(|key| key.to_string()).collect(),
        detail,
    };
    let with_modifier = |key: &str| format!("{modifier} {key}");
    vec![
        row("Play or pause", &["Space"], None),
        ShortcutRow {
            action: "Search tracks",
            keys: vec![with_modifier("K"), with_modifier("F")],
            detail: None,
        },
        ShortcutRow {
            action: "Open settings",
            keys: vec![with_modifier(",")],
            detail: None,
        },
        ShortcutRow {
            action: "Jump to currently playing song",
            keys: vec![with_modifier("J")],
            detail: None,
        },
        row("Seek backward", &["←"], Some(seek.clone())),
        row("Seek forward", &["→"], Some(seek)),
        row(
            "Select previous track",
            &["↑"],
            Some("10 tracks with Shift".into()),
        ),
        row(
            "Select next track",
            &["↓"],
            Some("10 tracks with Shift".into()),
        ),
        row("Play selected track", &["Enter"], None),
        row("Love selected track", &["L"], None),
        row(
            "Add marker",
            &["M"],
            Some("At the playhead. Click its name to rename it".into()),
        ),
        row(
            "Hot cue jump / set",
            &["1–8"],
            Some("Jumps to cue 1–8, or sets it at the playhead if empty".into()),
        ),
        row(
            "Clear hot cue",
            &[
                if cfg!(target_os = "macos") {
                    "⌥"
                } else {
                    "Alt"
                },
                "1–8",
            ],
            Some("Removes hot cue 1–8 from the current track".into()),
        ),
        row(
            "Loop a section",
            &["Shift Drag"],
            Some("Across the waveform".into()),
        ),
        row(
            "Jump 8 bars",
            &["[", "]"],
            Some("Back or forward, from the track's BPM. A loop moves with it".into()),
        ),
        row(
            "Jump 16 bars",
            &[
                if cfg!(target_os = "macos") {
                    "⌥"
                } else {
                    "Alt"
                },
                "[ ]",
            ],
            None,
        ),
        row(
            "Loop 4 bars",
            &["O"],
            Some("From the playhead. Press again to stop looping".into()),
        ),
        row("Halve or double the loop", &["-", "="], None),
        ShortcutRow {
            action: "Volume up",
            keys: vec![with_modifier("↑")],
            detail: Some(volume.clone()),
        },
        ShortcutRow {
            action: "Volume down",
            keys: vec![with_modifier("↓")],
            detail: Some(volume),
        },
    ]
}

/// The Shortcuts pane's sections: `shortcuts` grouped under Playing, Tracks and Waveform.
pub fn shortcut_sections(
    playback: &PlaybackSettings,
    modifier: &str,
) -> Vec<(&'static str, Vec<ShortcutRow>)> {
    const SECTIONS: [(&str, &[&str]); 3] = [
        (
            "Playing",
            &[
                "Play or pause",
                "Seek backward",
                "Seek forward",
                "Volume up",
                "Volume down",
            ],
        ),
        (
            "Tracks",
            &[
                "Search tracks",
                "Jump to currently playing song",
                "Select previous track",
                "Select next track",
                "Play selected track",
                "Love selected track",
            ],
        ),
        (
            "Waveform",
            &[
                "Add marker",
                "Hot cue jump / set",
                "Clear hot cue",
                "Loop a section",
                "Loop 4 bars",
                "Halve or double the loop",
                "Jump 8 bars",
                "Jump 16 bars",
                "Open settings",
            ],
        ),
    ];
    let rows = shortcuts(playback, modifier);
    SECTIONS
        .iter()
        .map(|(title, actions)| {
            let picked = actions
                .iter()
                .filter_map(|action| rows.iter().find(|row| row.action == *action).cloned())
                .collect();
            (*title, picked)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shortcut_lands_in_one_section() {
        let playback = PlaybackSettings::default();
        let all = shortcuts(&playback, "⌘");
        let sections = shortcut_sections(&playback, "⌘");
        let placed: Vec<_> = sections.iter().flat_map(|(_, rows)| rows).collect();
        assert_eq!(placed.len(), all.len());
        for row in &all {
            assert_eq!(placed.iter().filter(|placed| ***placed == *row).count(), 1);
        }
    }

    #[test]
    fn a_fresh_draft_has_no_changes() {
        let saved = AppSettings::default();
        let draft = SettingsDraft::new(&saved);
        assert!(!draft.any_changed(&saved));
    }

    #[test]
    fn toggling_a_format_keeps_card_order_and_never_empties() {
        let mut saved = AppSettings::default();
        saved.library.enabled_audio_extensions = vec![".flac".into()];
        let mut draft = SettingsDraft::new(&saved);
        draft.toggle_extension(".flac");
        assert_eq!(draft.library.enabled_audio_extensions, vec![".flac"]);
        draft.toggle_extension(".aac");
        draft.toggle_extension(".mp3");
        assert_eq!(
            draft.library.enabled_audio_extensions,
            vec![".mp3", ".flac", ".aac"]
        );
        assert!(draft.library_changed(&saved));
    }

    #[test]
    fn playback_save_keeps_the_sound_panel_settings() {
        let mut saved = AppSettings::default();
        saved.playback.playback_rate = 1.25;
        let mut draft = SettingsDraft::new(&saved);
        draft.playback.seek_step_seconds = 15.0;
        draft.playback.playback_rate = 1.0;
        assert!(draft.playback_changed(&saved));
        draft.apply_playback(&mut saved);
        assert_eq!(saved.playback.seek_step_seconds, 15.0);
        assert_eq!(saved.playback.playback_rate, 1.25);
    }

    #[test]
    fn disabling_remember_positions_clears_saved_positions() {
        let mut saved = AppSettings::default();
        saved.playback.remember_track_positions = true;
        saved.session.track_positions.insert("track-1".into(), 42.0);
        let mut draft = SettingsDraft::new(&saved);
        draft.playback.remember_track_positions = false;
        draft.apply_playback(&mut saved);
        assert!(!saved.playback.remember_track_positions);
        assert!(saved.session.track_positions.is_empty());
    }

    #[test]
    fn shortcut_details_use_the_saved_steps() {
        let playback = PlaybackSettings {
            seek_step_seconds: 10.0,
            ..PlaybackSettings::default()
        };
        let rows = shortcuts(&playback, "⌘");
        let seek = rows.iter().find(|row| row.action == "Seek forward");
        assert_eq!(
            seek.and_then(|row| row.detail.clone()).as_deref(),
            Some("10 seconds, or 20 with Shift")
        );
        assert_eq!(rows[1].keys, vec!["⌘ K", "⌘ F"]);
    }
}
