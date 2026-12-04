//! Folder scanning and merging, ported from `native-scanner.ts` and `mergeScannedFolder`.

mod merge;
mod reader;

pub use merge::{merge_scanned_folder, MergedScan};
pub use reader::{read_track, scan_folder, ScanError, ScanPhase, ScanProgress, ScannedFolder};

/// Version of the track fields the scanner fills; older tracks are read again.
pub const METADATA_VERSION: u32 = 2;
