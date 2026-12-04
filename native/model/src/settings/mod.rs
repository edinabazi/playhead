//! `AppSettings`, stored under the `settings` key, with Electron's defaults.

mod app;
mod session;

pub use app::{
    AppSettings, AppearanceSettings, EqualizerSettings, LastfmSettings, LibraryMode,
    LibrarySettings, PlaybackSettings, SoundCloudSettings, ToggleSettings, EQ_BAND_COUNT,
};
pub use session::{
    LevelMeterSettings, PlaybackQueue, QueueItem, QueueSource, RepeatMode, SessionSettings,
    SidebarGroupId, SortDirection, TrackListSettings, TrackListSort,
};
