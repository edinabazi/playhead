//! Shared header and row widths. The title fills the free space unless resized.

use gpui_kit::{div, px, Div, Styled};
use playhead_model::settings::TrackListSettings;
use playhead_model::track_list::{self, TrackColumn};

use crate::theme;
use crate::widgets::ghost_button;

/// Reserve at least three digits, then grow the whole column together.
fn index_width(count: usize) -> f32 {
    let digits = count.max(1).ilog10() + 1;
    digits.max(3) as f32 * 8.0
}

pub const CELL_GAP: f32 = theme::SPACE_3;
pub const COLUMNS_BUTTON: f32 = 28.0;
/// Align the chooser glyph with the right edge of the track list.
pub const COLUMNS_BLEED: f32 = (COLUMNS_BUTTON - ghost_button::ICON) / 2.0;
pub const HEADER_TOOLS: f32 = 2.0 * COLUMNS_BUTTON + theme::SPACE_1 - COLUMNS_BLEED;
/// Room for a short caption (e.g. Time) and its sort arrow.
const MIN_CAPTION: f32 = 48.0;

#[derive(Clone)]
pub struct ColumnLayout {
    pub index_width: f32,
    pub columns: Vec<(TrackColumn, Option<f32>)>,
    pub show_like_button: bool,
    pub show_menu_button: bool,
    /// The title was resized, so the actions cell takes the spare width instead.
    pub title_fixed: bool,
}

impl ColumnLayout {
    pub fn new(settings: &TrackListSettings, count: usize) -> Self {
        let columns: Vec<_> = track_list::visible_columns(settings)
            .into_iter()
            .map(|column| (column, track_list::column_width(settings, column)))
            .collect();
        let title_fixed = columns
            .iter()
            .any(|(column, width)| *column == TrackColumn::Title && width.is_some());
        Self {
            index_width: index_width(count),
            columns,
            show_like_button: settings.show_like_button,
            show_menu_button: settings.show_menu_button,
            title_fixed,
        }
    }

    pub fn has(&self, column: TrackColumn) -> bool {
        self.columns.iter().any(|(c, _)| *c == column)
    }

    fn actions_width(&self) -> f32 {
        match (self.show_like_button, self.show_menu_button) {
            (true, true) => 64.0,
            (false, false) => 0.0,
            _ => 28.0,
        }
    }

    /// Only the portion of the fixed header tools that extends into the last column.
    pub fn header_inset(&self, column: TrackColumn) -> f32 {
        if self.columns.last().map(|(last, _)| *last) != Some(column) {
            return 0.0;
        }
        let width = self.actions_width();
        if width == 0.0 {
            HEADER_TOOLS + CELL_GAP
        } else {
            (HEADER_TOOLS - width).max(0.0)
        }
    }

    fn min_width(&self, column: TrackColumn) -> f32 {
        column
            .min_width()
            .max(MIN_CAPTION + self.header_inset(column))
    }

    /// A cell sized for `width`, or flexing from the title's minimum. Sized cells give way down
    /// to their minimum when the list is narrower than the columns (Electron scrolls sideways).
    pub fn cell(&self, column: TrackColumn, width: Option<f32>) -> Div {
        match width {
            Some(width) => div()
                .flex_shrink(1.0)
                .flex_basis(px(width))
                .min_w(px(self.min_width(column))),
            // Allow an automatic title to yield space in a crowded list. Keep enough
            // room for the artwork, a short title and the header controls.
            None => div()
                .flex_1()
                .flex_basis(px(column.min_width()))
                .min_w(px(120.0)),
        }
    }

    /// Omit the whole cell when empty so the gap before it disappears too.
    pub fn actions_cell(&self) -> Option<Div> {
        let width = self.actions_width();
        if width == 0.0 {
            return None;
        }
        Some(if self.title_fixed {
            div().flex_1().min_w(px(width))
        } else {
            div().flex_none().w(px(width))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_fits_the_largest_one_based_number() {
        assert_eq!(index_width(0), 24.0);
        assert_eq!(index_width(999), 24.0);
        assert_eq!(index_width(1_000), 32.0);
        assert_eq!(index_width(10_000), 40.0);
    }

    #[test]
    fn last_heading_leaves_room_for_pinned_tools_with_any_row_buttons() {
        for (like, menu) in [(true, true), (true, false), (false, true), (false, false)] {
            let settings = TrackListSettings {
                show_like_button: like,
                show_menu_button: menu,
                columns: vec!["title".into(), "bpm".into(), "duration".into()],
                ..Default::default()
            };
            let layout = ColumnLayout::new(&settings, 0);
            assert_eq!(layout.header_inset(TrackColumn::Title), 0.0);
            assert_eq!(layout.header_inset(TrackColumn::Bpm), 0.0);

            let inset = layout.header_inset(TrackColumn::Duration);
            let trailing = if like || menu {
                layout.actions_width() + CELL_GAP
            } else {
                0.0
            };
            assert!(inset + trailing >= HEADER_TOOLS + CELL_GAP);
            assert!(layout.min_width(TrackColumn::Duration) - inset >= MIN_CAPTION);
            if like && menu {
                assert_eq!(inset, 0.0);
            }
        }
    }
}
