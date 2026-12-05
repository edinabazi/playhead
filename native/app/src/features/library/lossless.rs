//! Lossless checks for the library dialogs: a file's verdict from the cache, or worked out and
//! cached, and the short words a verdict gets on screen.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use playhead_core::lossless_check::{self, Verdict};
use playhead_model::records::LibraryTrack;

/// Whether `track` is a local file that claims to be lossless.
pub fn worth_checking(track: &LibraryTrack) -> bool {
    !track.is_remote() && lossless_check::claims_lossless(&track.path, track.bit_rate)
}

/// The cached verdict, if the file hasn't changed since it was checked.
pub fn cached(directory: &Path, track: &LibraryTrack) -> Option<Verdict> {
    lossless_check::read_verdict(directory, &track.id, &track.path)
}

/// The cached verdict, or the file checked now (and cached). `Err` when it can't be read.
pub fn verdict_for(
    directory: &Path,
    track: &LibraryTrack,
    cancel: &AtomicBool,
) -> Result<Verdict, String> {
    if let Some(verdict) = cached(directory, track) {
        return Ok(verdict);
    }
    let verdict = lossless_check::check_file(Path::new(&track.path), cancel)
        .map_err(|error| error.to_string())?;
    if let Err(error) = lossless_check::write_verdict(directory, &track.id, &track.path, verdict) {
        log::debug!(
            "couldn't cache the lossless check for {}: {error}",
            track.path
        );
    }
    Ok(verdict)
}

/// Whether the verdict is worth flagging.
pub fn suspect(verdict: Verdict) -> bool {
    matches!(verdict, Verdict::Lossy { .. } | Verdict::Upsampled { .. })
}

/// A badge's word for a flagged verdict.
pub fn badge(verdict: Verdict) -> Option<&'static str> {
    match verdict {
        Verdict::Lossy { .. } => Some("LOSSY SOURCE"),
        Verdict::Upsampled { .. } => Some("UPSAMPLED"),
        Verdict::Genuine | Verdict::Unknown => None,
    }
}

/// The full sentence for a flagged verdict ("Stops at 16.0 kHz, like a 128 kbps MP3").
pub fn sentence(verdict: Verdict) -> Option<String> {
    lossless_check::describe(verdict)
}
