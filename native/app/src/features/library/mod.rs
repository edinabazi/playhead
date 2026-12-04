//! Library mode's Artists and Albums lists and the artist/album detail card.

mod browser;
mod collection_art;
mod detail_header;
mod duplicates;

pub use browser::LibraryBrowser;
pub use collection_art::collection_art;
pub use detail_header::detail_header;
pub use duplicates::DuplicatesDialog;
