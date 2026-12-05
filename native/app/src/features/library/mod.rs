//! Library mode's Artists and Albums lists and the artist/album detail card.

mod browser;
mod collection_art;
mod detail_header;
mod duplicates;
mod file_paths;
mod lossless;
mod lossless_check;
mod missing_files;
mod spectrogram;

pub use browser::LibraryBrowser;
pub use collection_art::collection_art;
pub use detail_header::detail_header;
pub use duplicates::DuplicatesDialog;
pub use lossless_check::LosslessCheckDialog;
pub use missing_files::MissingFilesDialog;
pub use spectrogram::SpectrogramDialog;
