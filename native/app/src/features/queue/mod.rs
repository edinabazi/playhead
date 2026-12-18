//! The queue sidebar (`QueuePanel.tsx`): what is playing, what comes next, and drag to reorder.

mod drag;
mod motion;
mod panel;
mod row;

pub use panel::{QueueEvent, QueuePanel};
