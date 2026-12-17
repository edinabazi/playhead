//! Where menus open (`menu-position.ts`): at a point, kept 8 px inside the window, flipped left
//! or above when they would not fit, and which side a submenu opens on.

const MARGIN: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// The point is the menu's top-left corner.
    Left,
    /// The point is the menu's top-right corner (`getMenuPointFromElement`).
    Right,
}

/// `clampMenuPoint`: the menu's top-left for a `width` × `height` menu opened at `(x, y)` in a
/// `window_width` × `window_height` window.
pub fn clamp_menu_point(
    (x, y): (f32, f32),
    align: Align,
    (width, height): (f32, f32),
    (window_width, window_height): (f32, f32),
) -> (f32, f32) {
    let preferred_x = if align == Align::Right { x - width } else { x };
    let fits_right = preferred_x + width + MARGIN <= window_width;
    let left = if align == Align::Right || fits_right {
        preferred_x
    } else {
        x - width
    };
    let fits_below = y + height + MARGIN <= window_height;
    let fits_above = y - height - MARGIN >= 0.0;
    let top = if !fits_below && fits_above {
        y - height
    } else {
        y
    };
    (
        left.min(window_width - width - MARGIN).max(MARGIN),
        top.min(window_height - height - MARGIN).max(MARGIN),
    )
}

/// `shouldOpenSubmenuLeft`: a submenu opens to the left of a trigger spanning `left..right`
/// when it would not fit on the right and does on the left.
pub fn submenu_opens_left(left: f32, right: f32, submenu_width: f32, window_width: f32) -> bool {
    right + submenu_width + MARGIN > window_width && left > submenu_width + MARGIN
}

/// `getColumnMenuPosition`: the 248 px column menu under its trigger (`top`..`bottom`, right
/// edge `right`), or above it when there is less than 280 px below and more above. Returns the
/// left, the top for a `height` tall menu, whether it opened above, and its max height.
pub fn column_menu(
    (right, top, bottom): (f32, f32, f32),
    height: f32,
    (window_width, window_height): (f32, f32),
) -> (f32, f32, bool, f32) {
    const WIDTH: f32 = 248.0;
    const EDGE: f32 = 12.0;
    const GAP: f32 = 8.0;
    let below = window_height - bottom - GAP - EDGE;
    let above = top - GAP - EDGE;
    let opens_above = below < 280.0 && above > below;
    // Let the row buttons and resets fit without scrolling when the window has room.
    let max_height = (if opens_above { above } else { below }).max(160.0);
    let height = height.min(max_height);
    let left = (right - WIDTH).min(window_width - WIDTH - EDGE).max(EDGE);
    let y = if opens_above {
        top - GAP - height
    } else {
        bottom + GAP
    };
    (left, y, opens_above, max_height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_column_menu_opens_below_unless_cramped() {
        let window = (1000.0, 800.0);
        assert_eq!(
            column_menu((960.0, 300.0, 328.0), 480.0, window),
            (712.0, 336.0, false, 452.0)
        );
        assert_eq!(
            column_menu((960.0, 600.0, 628.0), 480.0, window),
            (712.0, 112.0, true, 580.0)
        );
        assert_eq!(
            column_menu((960.0, 250.0, 278.0), 610.0, (1000.0, 980.0)),
            (712.0, 286.0, false, 682.0)
        );
    }

    #[test]
    fn keeps_menus_inside_the_window() {
        let window = (1000.0, 800.0);
        assert_eq!(
            clamp_menu_point((900.0, 100.0), Align::Right, (224.0, 300.0), window),
            (676.0, 100.0)
        );
        // A right-click near the right edge flips to the pointer's left.
        assert_eq!(
            clamp_menu_point((900.0, 100.0), Align::Left, (224.0, 300.0), window),
            (676.0, 100.0)
        );
        // Near the bottom it opens above the point.
        assert_eq!(
            clamp_menu_point((100.0, 700.0), Align::Left, (224.0, 300.0), window),
            (100.0, 400.0)
        );
        // Too tall either way: pinned 8 px from the bottom.
        assert_eq!(
            clamp_menu_point((100.0, 300.0), Align::Left, (224.0, 600.0), window),
            (100.0, 192.0)
        );
    }

    #[test]
    fn submenus_open_left_only_with_room() {
        assert!(!submenu_opens_left(500.0, 700.0, 208.0, 1000.0));
        assert!(submenu_opens_left(500.0, 900.0, 208.0, 1000.0));
        assert!(!submenu_opens_left(100.0, 900.0, 208.0, 1000.0));
    }
}
