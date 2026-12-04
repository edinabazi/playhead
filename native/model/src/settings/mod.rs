//! `AppSettings`, stored under the `settings` key, with Electron's defaults.

mod advanced;
mod app;
mod draft;
mod session;

pub use advanced::{AdvancedAction, Confirmation};
pub use app::{
    AppSettings, AppearanceSettings, EqualizerSettings, LastfmSettings, LibraryMode,
    LibrarySettings, PlaybackSettings, SoundCloudSettings, ToggleSettings, EQ_BAND_COUNT,
};
pub use draft::{
    footer_status, shortcuts, SettingsCategory, SettingsDraft, ShortcutRow, FILE_FORMATS,
    SEEK_STEPS, TRANSPARENCY_RANGE, VOLUME_STEPS, WINDOW_CORNERS,
};
pub use session::{
    LevelMeterSettings, PlaybackQueue, QueueItem, QueueSource, RepeatMode, SessionSettings,
    SidebarGroupId, SortDirection, TrackListSettings, TrackListSort,
};
