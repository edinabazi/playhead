//! Sizes and radii. The design system's tokens come first; the Electron values below them go as
//! each view moves onto the design system (`docs/gpui-rewrite.md`, Design system pass).

use std::time::Duration;

/// A 4 px grid: `space-1` to `space-9`.
pub const SPACE_1: f32 = 2.0;
pub const SPACE_2: f32 = 4.0;
pub const SPACE_3: f32 = 8.0;
pub const SPACE_4: f32 = 10.0;
pub const SPACE_5: f32 = 12.0;
pub const SPACE_6: f32 = 16.0;
pub const SPACE_7: f32 = 20.0;
pub const SPACE_8: f32 = 24.0;
/// Between sections on a page. Space, not a box, separates them.
pub const SPACE_9: f32 = 32.0;

/// A sidebar row.
pub const ROW_SIDEBAR: f32 = 40.0;
/// A settings row's least height; it grows with a two-line description.
pub const ROW_SETTING: f32 = 56.0;
/// A track row, with `ART_ROW` artwork.
pub const ROW_TRACK: f32 = 56.0;
/// The sidebar column, on `frame`.
pub const SIDEBAR_COLUMN: f32 = 236.0;
pub const ART_ROW: f32 = 40.0;
pub const ART_PLAYER: f32 = 56.0;

/// Segments inside a control; keycaps.
pub const RADIUS_XS: f32 = 5.0;
/// Rows, icon buttons, artwork.
pub const RADIUS_SM: f32 = 8.0;
/// The page card; fields.
pub const RADIUS_MD: f32 = 10.0;
/// Menus, popovers, dialogs, the floating player.
pub const RADIUS_LG: f32 = 14.0;
/// Large artwork.
pub const RADIUS_XL: f32 = 20.0;
/// Buttons with words, chips, switches, Play.
pub const RADIUS_FULL: f32 = 9999.0;

/// `shadow-floating` and `shadow-overlay`: offset and blur (colours in `palette`).
pub const SHADOW_FLOATING_Y: f32 = 8.0;
pub const SHADOW_FLOATING_BLUR: f32 = 20.0;
pub const SHADOW_OVERLAY_Y: f32 = 14.0;
pub const SHADOW_OVERLAY_BLUR: f32 = 30.0;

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
