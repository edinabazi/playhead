//! The Settings dialog's panes, in the order its sidebar lists them.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsCategory {
    General,
    Library,
    Playback,
    Sound,
    Appearance,
    Shortcuts,
    Accounts,
    Data,
}

impl SettingsCategory {
    pub const ALL: [Self; 8] = [
        Self::General,
        Self::Library,
        Self::Playback,
        Self::Sound,
        Self::Appearance,
        Self::Shortcuts,
        Self::Accounts,
        Self::Data,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Library => "Library",
            Self::Playback => "Playback",
            Self::Sound => "Sound",
            Self::Appearance => "Appearance",
            Self::Shortcuts => "Shortcuts",
            Self::Accounts => "Accounts",
            Self::Data => "Data",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::General => "How Playhead starts and runs, and what it shares.",
            Self::Library => "Your folders, what gets scanned and how it's listed.",
            Self::Playback => "What happens between, during and after tracks.",
            Self::Sound => "How audio reaches your output.",
            Self::Appearance => "Theme, transparency, motion and the player's buttons.",
            Self::Shortcuts => "The keyboard, and how far each key moves.",
            Self::Accounts => "Last.fm, SoundCloud and Discord.",
            Self::Data => "Backups, caches and starting over.",
        }
    }
}
