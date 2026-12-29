//! App state held in GPUI entities. Each store wraps model types and tells views when they change;
//! the rules themselves live in `playhead-model`.

pub mod library;
pub mod tracks;

pub use library::{LibraryEvent, LibraryStore};
pub use tracks::TrackListStore;
pub mod playback;
pub use playback::{PlaybackEvent, PlaybackStore};
pub mod toasts;
pub use toasts::ToastStore;
pub mod scan;
pub use scan::{ScanEvent, ScanKind, ScanStore};
pub mod search_db;
pub use search_db::SearchDb;
pub mod watcher;
pub use watcher::FolderWatcher;
pub mod analysis;
pub mod cover_color;
pub mod desktop_colors;
pub mod health;
pub mod integrations;
pub mod lyrics;
pub mod updater;
pub use analysis::AnalysisQueue;
pub use cover_color::CoverColorStore;
pub use desktop_colors::DesktopColorsStore;
pub use health::HealthStore;
pub use integrations::{IntegrationsEvent, IntegrationsStore};
pub use lyrics::LyricsStore;
pub use updater::{UpdateStatus, UpdaterEvent, UpdaterStore};
