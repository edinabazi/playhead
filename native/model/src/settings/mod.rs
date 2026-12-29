//! `AppSettings`, stored under the `settings` key, with Electron's defaults.

mod advanced;
mod app;
mod category;
mod choices;
mod dj;
mod general;
mod look;
mod session;
mod shortcut_list;
mod tools;

pub use advanced::{AdvancedAction, Confirmation};
pub use app::{
    AppSettings, AppearanceSettings, DeviceEqProfile, DoubleClick, EqualizerSettings,
    LastfmSettings, LibraryMode, LibrarySettings, MarkerPlaybackSettings, PlaybackSettings,
    ReplayGainMode, SoundCloudSettings, ToggleSettings, EQ_BAND_COUNT,
};
pub use category::SettingsCategory;
pub use dj::{BpmRange, DjSettings, KeyNotation, JUMP_SIZES, LOOP_LENGTHS};
pub use general::{GeneralSettings, HistorySettings, PlayCounts};
pub use choices::{
    set_remember_positions, toggle_extension, CROSSFADE_STEPS, FILE_FORMATS, SEEK_STEPS,
    TRANSPARENCY_RANGE, VOLUME_STEPS,
};
pub use shortcut_list::{shortcut_sections, shortcuts, ShortcutRow, PRIMARY_MODIFIER};
pub use look::{Appearance, ThemePreference, TooltipDelay, WaveformColor};
pub use session::{
    LevelMeterSettings, PlaybackQueue, QueueItem, QueueSource, RepeatMode, SessionSettings,
    SidebarGroupId, SortDirection, TrackListSettings, TrackListSort,
};
pub use tools::PlayerTools;
