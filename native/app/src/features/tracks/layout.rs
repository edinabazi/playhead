//! Shared header and row widths. The title fills the free space unless resized.

use gpui_kit::{div, px, Div, Styled};
use playhead_model::settings::TrackListSettings;
use playhead_model::track_list::{self, TrackColumn};

use crate::theme;

/// The number column; with the gap after it, the design system's 32 px.
pub const INDEX_WIDTH: f32 = 24.0;
pub const CELL_GAP: f32 = theme::SPACE_3;

#[derive(Clone)]
pub struct ColumnLayout {
    pub columns: Vec<(TrackColumn, Option<f32>)>,
    pub show_like_button: bool,
    pub show_menu_button: bool,
    /// The title was resized, so the actions cell takes the spare width instead.
    pub title_fixed: bool,
}

impl ColumnLayout {
    pub fn new(settings: &TrackListSettings) -> Self {
        let columns: Vec<_> = track_list::visible_columns(settings)
            .into_iter()
            .map(|column| (column, track_list::column_width(settings, column)))
            .collect();
        let title_fixed = columns
            .iter()
            .any(|(column, width)| *column == TrackColumn::Title && width.is_some());
        Self {
            columns,
            show_like_button: settings.show_like_button,
            show_menu_button: settings.show_menu_button,
            title_fixed,
        }
    }

    pub fn has(&self, column: TrackColumn) -> bool {
        self.columns.iter().any(|(c, _)| *c == column)
    }

    /// A cell sized for `width`, or flexing from the title's minimum. Sized cells give way down
    /// to their minimum when the list is narrower than the columns (Electron scrolls sideways).
    pub fn cell(column: TrackColumn, width: Option<f32>) -> Div {
        match width {
            Some(width) => div()
                .flex_shrink(1.0)
                .flex_basis(px(width))
                .min_w(px(column.min_width())),
            None => div().flex_1().min_w(px(column.min_width())),
        }
    }

    /// Omit the whole cell when empty so the gap before it disappears too.
    pub fn actions_cell(&self) -> Option<Div> {
        let width = match (self.show_like_button, self.show_menu_button) {
            (true, true) => 64.0,
            (false, false) => return None,
            _ => 28.0,
        };
        Some(if self.title_fixed {
            div().flex_1().min_w(px(width))
        } else {
            div().flex_none().w(px(width))
        })
    }
}
