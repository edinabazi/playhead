//! Shared pieces every feature uses. Restyle Kit components here rather than in each view.

pub mod icon;
pub mod icon_button;

pub use icon::Icon;
pub use icon_button::IconButton;

pub mod artwork;
pub mod now_playing;
pub mod switch;

pub use switch::Switch;
