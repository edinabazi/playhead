//! First-run onboarding: which flow a launch gets, the listener types a person picks, and the
//! settings each one sets up. The screens themselves live in the app.

mod guess;
mod listener;

pub use guess::{guess, LibraryFacts, LOSSLESS};
pub use listener::{apply, reapply, Listener};

/// The version whose onboarding a data folder has seen, kept in `native-runtime.json`.
pub const ONBOARDING_VERSION: &str = "1.0";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    /// Nothing to play yet: welcome, add music, how you listen, pick a look.
    NewListener,
    /// A library carried over from 0.x: what changed, what's new (ordered by a guess at how they
    /// listen, without touching their settings), pick a look.
    Upgrade,
}

/// Which onboarding this launch shows, if any. `seen` is the version recorded once a flow was
/// finished or skipped; `has_music` is whether the library has any folder or network source.
pub fn flow(seen: Option<&str>, has_music: bool) -> Option<Flow> {
    if seen.is_some_and(|seen| seen == ONBOARDING_VERSION) {
        return None;
    }
    Some(if has_music {
        Flow::Upgrade
    } else {
        Flow::NewListener
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_library_gets_the_new_listener_flow() {
        assert_eq!(flow(None, false), Some(Flow::NewListener));
    }

    #[test]
    fn a_library_without_the_marker_came_from_an_older_version() {
        assert_eq!(flow(None, true), Some(Flow::Upgrade));
        assert_eq!(flow(Some("0.9"), true), Some(Flow::Upgrade));
    }

    #[test]
    fn nothing_shows_once_this_version_was_seen() {
        assert_eq!(flow(Some(ONBOARDING_VERSION), true), None);
        assert_eq!(flow(Some(ONBOARDING_VERSION), false), None);
    }
}
