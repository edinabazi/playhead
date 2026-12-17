//! Modal dialogs. Each one is a view that emits `DismissEvent` when it is done; the root view
//! holds at most one and draws it over everything.

mod changelog;
mod confirm;
mod listenbrainz;
mod name;
mod network_source;
mod smart_playlist;

pub use changelog::ChangelogDialog;
pub use confirm::ConfirmDialog;
pub use listenbrainz::ListenBrainzDialog;
pub use name::NameDialog;
pub use network_source::NetworkSourceDialog;
pub use smart_playlist::SmartPlaylistDialog;

use std::rc::Rc;

use gpui_kit::{App, Window};

/// What a dialog does when it is accepted, before it closes.
pub type Accept<T> = Rc<dyn Fn(T, &mut Window, &mut App) + 'static>;
