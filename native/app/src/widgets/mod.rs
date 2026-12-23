//! Shared pieces every feature uses. Restyle Kit components here rather than in each view.

pub mod icon;
pub mod icon_button;
pub mod menu;

pub use icon::Icon;
pub use icon_button::IconButton;

pub mod app_icon;
pub mod artwork;
pub mod button;
pub mod chip;
pub mod dialog_motion;
pub mod disclosure;
pub mod drag_pill;
pub mod drop_line;
pub mod field;
pub mod ghost_button;
pub mod glide;
pub mod halo_button;
pub mod heart;
pub mod modal;
pub mod motion;
pub mod now_playing;
pub mod pill;
pub mod segmented;
pub mod select;
pub mod surface;
pub mod switch;
pub mod tooltip;
pub mod tooltip_host;
pub mod tracked;

pub use button::{Button, ButtonVariant};
pub use switch::Switch;
