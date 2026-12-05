//! What to tell the listener when a track cannot play (`playbackFailure` in `shared/playback.ts`).
//! The engine reports failures as text, so the kind is read from the OS error it carries.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    Unavailable,
    Missing,
    Denied,
    Decode,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaybackFailure {
    pub kind: FailureKind,
    pub title: &'static str,
    pub message: &'static str,
}

fn failure(kind: FailureKind, title: &'static str, message: &'static str) -> PlaybackFailure {
    PlaybackFailure {
        kind,
        title,
        message,
    }
}

pub fn classify(error: &str) -> PlaybackFailure {
    let text = error.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| text.contains(needle));
    if has(&["casting failed", "airplay", "dlna"]) {
        return failure(
            FailureKind::Unavailable,
            "Couldn't cast to speaker",
            "Check that the speaker is awake and on the same network, then retry.",
        );
    }
    if has(&[
        "input/output error",
        "stale",
        "timed out",
        "not connected",
        "no such device",
        "host is unreachable",
        "network is unreachable",
        "network is down",
        "connection reset",
    ]) {
        return failure(
            FailureKind::Unavailable,
            "Drive unavailable",
            "Check the drive or network connection, then retry.",
        );
    }
    if has(&["no such file", "not a directory", "not found"]) {
        return failure(
            FailureKind::Missing,
            "File unavailable",
            "The file may have moved, or its drive is disconnected.",
        );
    }
    if has(&["permission denied", "operation not permitted"]) {
        return failure(
            FailureKind::Denied,
            "Can't access this file",
            "Check the file or shared folder permissions, then retry.",
        );
    }
    if has(&["no space left"]) {
        return failure(
            FailureKind::Unavailable,
            "Not enough disk space",
            "Free some space for temporary playback, then retry.",
        );
    }
    if has(&[
        "decod",
        "not supported",
        "unsupported",
        "no supported",
        "probe",
        "malformed",
    ]) {
        return failure(
            FailureKind::Decode,
            "Couldn't play this track",
            "The audio may be damaged or use an unsupported format.",
        );
    }
    failure(
        FailureKind::Unknown,
        "Playback interrupted",
        "This track couldn't be played. Try loading it again.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_os_error() {
        assert_eq!(
            classify("open: No such file or directory (os error 2)").kind,
            FailureKind::Missing
        );
        assert_eq!(
            classify("Permission denied (os error 13)").title,
            "Can't access this file"
        );
        assert_eq!(
            classify("Input/output error (os error 5)").title,
            "Drive unavailable"
        );
        assert_eq!(
            classify("No space left on device").title,
            "Not enough disk space"
        );
        assert_eq!(
            classify("symphonia: unsupported codec").kind,
            FailureKind::Decode
        );
        assert_eq!(
            classify("Casting failed: AirPlay /play failed with HTTP 403").title,
            "Couldn't cast to speaker"
        );
        assert_eq!(classify("something odd").title, "Playback interrupted");
    }
}
