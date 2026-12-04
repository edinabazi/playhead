//! Sizes, radii and durations from the Electron layout.

use std::time::Duration;

/// `p-4` and `gap-4` on `.app-shell`.
pub const SHELL_PADDING: f32 = 16.0;
pub const SHELL_GAP: f32 = 16.0;
/// `sidebarWidth` in `App.tsx`.
pub const SIDEBAR_WIDTH: f32 = 260.0;
/// Panels inset from the window edge. Electron derived this from its custom window radius; with
/// native corners the panels keep a fixed radius that sits well inside the system's.
pub const PANEL_RADIUS: f32 = 16.0;
/// `pt-[54px] px-[18px] pb-[18px]` on the sidebar.
pub const SIDEBAR_PADDING_TOP: f32 = 54.0;
pub const SIDEBAR_PADDING_X: f32 = 18.0;
pub const SIDEBAR_PADDING_BOTTOM: f32 = 18.0;
pub const SIDEBAR_GROUP_GAP: f32 = 30.0;
pub const SIDEBAR_ITEM_HEIGHT: f32 = 28.0;
pub const SIDEBAR_ITEM_RADIUS: f32 = 8.0;
pub const SIDEBAR_INDENT: f32 = 12.0;
pub const LOGO_HEIGHT: f32 = 26.0;
pub const LOGO_WIDTH: f32 = 26.0 * 188.0 / 55.0;
/// Round icon buttons, `size-8`.
pub const ICON_BUTTON: f32 = 32.0;
/// The draggable strip along the top of the main column (`h-8`).
pub const TOP_DRAG_HEIGHT: f32 = 32.0;
/// Gap between the main column's sections (`gap-[10px]`).
pub const MAIN_GAP: f32 = 10.0;

/// Type scale.
pub const TEXT_XS: f32 = 11.0;
pub const TEXT_SM: f32 = 13.0;
pub const TEXT_BASE: f32 = 14.0;
pub const TEXT_MD: f32 = 15.0;
pub const TEXT_LG: f32 = 17.0;
pub const TEXT_TITLE: f32 = 18.0;
/// `letter-spacing: -0.3px` on `body`.
pub const LETTER_SPACING: f32 = -0.3;

/// Track list.
pub const TRACK_ROW_HEIGHT: f32 = 56.0;
pub const TRACK_ARTWORK: f32 = 40.0;
pub const TRACK_HEADER_HEIGHT: f32 = 34.0;

/// macOS traffic lights, `trafficLightPosition` in `create-window.ts`.
pub const TRAFFIC_LIGHT_X: f32 = 35.0;
pub const TRAFFIC_LIGHT_Y: f32 = 38.0;

pub const HOVER_DURATION: Duration = Duration::from_millis(150);
