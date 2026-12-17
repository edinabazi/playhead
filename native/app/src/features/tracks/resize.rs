//! Column resizing (`ColumnResizeHandle.tsx`): drag the line at a header cell's right edge to
//! resize the column, double-click it to go back to the default width.

use gpui_kit::{
    div, prelude::*, px, App, Context, DragMoveEvent, Empty, Entity, IntoElement, Render,
    SharedString, Styled, Window,
};
use playhead_model::track_list::TrackColumn;

use super::track_list::TrackList;
use crate::theme;

/// The grip's width, out past the cell's edge, and height; the line it shows on hover.
const HANDLE_WIDTH: f32 = 8.0;
const HANDLE_HEIGHT: f32 = 28.0;
const LINE_HEIGHT: f32 = 16.0;

/// The column whose edge is being dragged.
#[derive(Clone, Copy, Debug)]
pub struct ResizeColumn(pub TrackColumn);

/// Nothing follows the pointer while resizing; the column itself moves.
pub struct ResizeGhost;

impl Render for ResizeGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The 8 px grip over the gap to the right of a header cell.
pub fn handle(column: TrackColumn, inset: f32, list: &Entity<TrackList>) -> impl IntoElement {
    let group = SharedString::from(format!("resize-{}", column.id()));
    let list = list.clone();
    let mut grip = div()
        .id(group.clone())
        .absolute()
        .top_0()
        .right(px(inset - HANDLE_WIDTH))
        .h(px(HANDLE_HEIGHT))
        .w(px(HANDLE_WIDTH))
        .flex()
        .items_center()
        .justify_center()
        .cursor_col_resize();
    if crate::window::native_layers::SUPPORTED {
        grip = crate::window::native_layers::control_hover_line(
            grip,
            crate::window::native_layers::HoverScope::TrackList,
            1.0,
            LINE_HEIGHT,
        );
    } else {
        grip = grip.group(group.clone()).child(
            div()
                .w(px(1.0))
                .h(px(LINE_HEIGHT))
                .rounded_full()
                .bg(theme::line_strong())
                .invisible()
                .group_hover(group, |line| line.visible()),
        );
    }
    grip.on_drag(ResizeColumn(column), |_, _, _, cx| cx.new(|_| ResizeGhost))
        .on_click(move |event, _, cx| {
            if event.click_count() >= 2 {
                cx.stop_propagation();
                list.update(cx, |list, cx| list.resize_column(column, None, cx));
            }
        })
}

/// Follows the pointer for the column being dragged. The title cell also reports its width, so
/// resizing another column first can fix the title where it was.
pub fn on_move(
    column: TrackColumn,
    inset: f32,
    list: &Entity<TrackList>,
) -> impl Fn(&DragMoveEvent<ResizeColumn>, &mut Window, &mut App) + 'static {
    let list = list.clone();
    move |event, _, cx| {
        let ResizeColumn(dragged) = *event.drag(cx);
        let bounds = event.bounds;
        if dragged == column {
            // The last grip sits before the header tools, inside the full row cell.
            let width = f32::from(event.event.position.x - bounds.left()) + inset;
            list.update(cx, |list, cx| list.resize_column(column, Some(width), cx));
        } else if column == TrackColumn::Title {
            let width = f32::from(bounds.size.width);
            list.update(cx, |list, _| list.note_title_width(width));
        }
    }
}
