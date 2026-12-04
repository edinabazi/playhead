//! The left column, straight on the window's frame: the header buttons and the library groups.

mod folders;
mod group;
mod groups;
mod header;
mod item;
mod menus;
mod pill;
mod view;

pub use header::SidebarHeader;
pub use view::{Sidebar, SidebarEvent};
