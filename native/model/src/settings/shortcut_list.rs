//! The Shortcuts pane's list, with the saved seek and volume steps in its details.

use super::PlaybackSettings;

/// Display label for the app's `primary_key!` bindings.
pub const PRIMARY_MODIFIER: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Ctrl"
};
const ALT_MODIFIER: &str = if cfg!(target_os = "macos") {
    "⌥"
} else {
    "Alt"
};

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
pub fn shortcuts(playback: &PlaybackSettings) -> Vec<ShortcutRow> {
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
    let with_modifier = |key: &str| format!("{PRIMARY_MODIFIER} {key}");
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
        ShortcutRow {
            action: "Clear hot cue",
            keys: vec![format!("{ALT_MODIFIER} 1–8")],
            detail: Some("Removes hot cue 1–8 from the current track".into()),
        },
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
        ShortcutRow {
            action: "Jump 16 bars",
            keys: vec![format!("{ALT_MODIFIER} ["), format!("{ALT_MODIFIER} ]")],
            detail: None,
        },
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
pub fn shortcut_sections(playback: &PlaybackSettings) -> Vec<(&'static str, Vec<ShortcutRow>)> {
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
    let rows = shortcuts(playback);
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
        let all = shortcuts(&playback);
        let sections = shortcut_sections(&playback);
        let placed: Vec<_> = sections.iter().flat_map(|(_, rows)| rows).collect();
        assert_eq!(placed.len(), all.len());
        for row in &all {
            assert_eq!(placed.iter().filter(|placed| ***placed == *row).count(), 1);
        }
    }

    #[test]
    fn shortcut_details_use_the_saved_steps() {
        let playback = PlaybackSettings {
            seek_step_seconds: 10.0,
            ..PlaybackSettings::default()
        };
        let rows = shortcuts(&playback);
        let seek = rows.iter().find(|row| row.action == "Seek forward");
        assert_eq!(
            seek.and_then(|row| row.detail.clone()).as_deref(),
            Some("10 seconds, or 20 with Shift")
        );
    }

    #[test]
    fn shortcut_sections_show_platform_modifiers_with_each_key() {
        let sections = shortcut_sections(&PlaybackSettings::default());
        let keys = |action: &str| {
            &sections
                .iter()
                .flat_map(|(_, rows)| rows)
                .find(|row| row.action == action)
                .unwrap()
                .keys
        };
        let (primary, alt) = if cfg!(target_os = "macos") {
            ("⌘", "⌥")
        } else {
            ("Ctrl", "Alt")
        };
        assert_eq!(
            keys("Search tracks"),
            &[format!("{primary} K"), format!("{primary} F")]
        );
        assert_eq!(keys("Open settings"), &[format!("{primary} ,")]);
        assert_eq!(
            keys("Jump to currently playing song"),
            &[format!("{primary} J")]
        );
        assert_eq!(keys("Volume up"), &[format!("{primary} ↑")]);
        assert_eq!(keys("Volume down"), &[format!("{primary} ↓")]);
        assert_eq!(keys("Clear hot cue"), &[format!("{alt} 1–8")]);
        assert_eq!(
            keys("Jump 16 bars"),
            &[format!("{alt} ["), format!("{alt} ]")]
        );
    }
}
