//! Sizes and radii. The design system's tokens come first; the Electron values below them go as
//! each view moves onto the design system (`docs/gpui-rewrite.md`, Design system pass).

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
pub const ROW_SIDEBAR: f32 = 32.0;

/// The line a control's word sits on (buttons, segments). Footnote's 17.5 rounds the word a
/// pixel low in a 28 or 32 px control; a whole pixel centres it.
pub const LINE_CONTROL: f32 = 18.0;
/// A compact control: a select, a field inside a row of controls.
pub const CONTROL: f32 = 32.0;
/// A text field on its own line.
pub const FIELD: f32 = 36.0;
/// The logo in the sidebar's header row, at its 188 × 55 proportions.
pub const LOGO_HEIGHT: f32 = 26.0;
pub const LOGO_WIDTH: f32 = 26.0 * 188.0 / 55.0;
/// Above the sidebar's header row on macOS: the traffic lights, and 13 pt under them.
pub const TITLEBAR_INSET: f32 = TRAFFIC_LIGHT_Y + 27.0;
/// A list row's padding. Rows are widened by it on both sides, so their fill reaches past the
/// page's column while their content sits on it, as the sidebar's rows do.
pub const ROW_INSET: f32 = SPACE_5;
/// A track row, with `ART_ROW` artwork.
pub const ROW_TRACK: f32 = 56.0;
/// The sidebar column, its floating card included (also the minimum width when resizing).
pub const SIDEBAR_COLUMN: f32 = 236.0;
/// Maximum sidebar column width when dragged wider (+100 px over the default minimum).
pub const SIDEBAR_MAX_COLUMN: f32 = SIDEBAR_COLUMN + 100.0;
/// How far the sidebar's card sits in from the window's edges.
pub const SIDEBAR_INSET: f32 = SPACE_3;
pub const ART_ROW: f32 = 40.0;
/// Between a row's artwork and its title.
pub const ART_TEXT_GAP: f32 = 14.0;
/// The track list's column head.
pub const ROW_HEAD: f32 = 32.0;
pub const ART_PLAYER: f32 = 56.0;

/// Segments inside a control; keycaps.
pub const RADIUS_XS: f32 = 5.0;
/// Rows, icon buttons, artwork.
pub const RADIUS_SM: f32 = 8.0;
/// The page card; fields.
pub const RADIUS_MD: f32 = 10.0;
/// Menus, popovers, dialogs, the floating player.
pub const RADIUS_LG: f32 = 14.0;
/// Buttons with words, chips, switches, Play.
pub const RADIUS_FULL: f32 = 9999.0;

/// `shadow-floating` and `shadow-overlay`: offset and blur (colours in `palette`).
pub const SHADOW_FLOATING_Y: f32 = 8.0;
pub const SHADOW_FLOATING_BLUR: f32 = 20.0;
pub const SHADOW_OVERLAY_Y: f32 = 14.0;
pub const SHADOW_OVERLAY_BLUR: f32 = 30.0;
/// `shadow-raised`: a knob or a chosen segment, just off the surface.
pub const SHADOW_RAISED_Y: f32 = 1.0;
pub const SHADOW_RAISED_BLUR: f32 = 2.0;

/// Lucide's stroke everywhere; the bundled SVGs are drawn at it.
pub const ICON_STROKE: f32 = 1.5;

/// Round icon buttons, `size-8`.
pub const ICON_BUTTON: f32 = 32.0;

/// macOS traffic lights, inside the sidebar's card: on the logo's and the row icons' left edge,
/// which sits `SIDEBAR_COLUMN_INSET` inside the card, and the same distance below its top, so
/// they sit square in its corner. (GPUI draws the close button 1 pt lower than asked.)
pub const TRAFFIC_LIGHT_X: f32 = SIDEBAR_INSET + SIDEBAR_COLUMN_INSET;
pub const TRAFFIC_LIGHT_Y: f32 = SIDEBAR_INSET + SIDEBAR_COLUMN_INSET - 1.0;
/// Where the sidebar's content starts inside its card, as drawn (icon and logo glyph edges).
pub const SIDEBAR_COLUMN_INSET: f32 = 21.5;
