//! Library mode's Artists and Albums lists and the artist/album detail card.

mod browser;
mod collection_art;
mod detail_header;
mod duplicates;
mod file_paths;
mod missing_files;

pub use browser::LibraryBrowser;
pub use collection_art::collection_art;
pub use detail_header::detail_header;
pub use duplicates::DuplicatesDialog;
pub use missing_files::MissingFilesDialog;
