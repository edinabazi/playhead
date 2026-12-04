//! Column resizing (`ColumnResizeHandle.tsx`): drag the line at a header cell's right edge to
//! resize the column, double-click it to go back to the default width.

use gpui_kit::{
    div, prelude::*, px, App, Context, DragMoveEvent, Empty, Entity, IntoElement, Render,
    SharedString, Styled, Window,
};
use playhead_model::track_list::TrackColumn;

use super::track_list::TrackList;
use crate::theme;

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
pub fn handle(column: TrackColumn, list: &Entity<TrackList>) -> impl IntoElement {
    let group = SharedString::from(format!("resize-{}", column.id()));
    let list = list.clone();
    div()
        .id(group.clone())
        .group(group.clone())
        .absolute()
        .top_0()
        .right(px(-8.0))
        .h(px(28.0))
        .w(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_col_resize()
        .child(
            div()
                .w(px(1.0))
                .h(px(16.0))
                .rounded_full()
                .bg(theme::white(0.25))
                .invisible()
                .group_hover(group, |line| line.visible()),
        )
        .on_drag(ResizeColumn(column), |_, _, _, cx| cx.new(|_| ResizeGhost))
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
    list: &Entity<TrackList>,
) -> impl Fn(&DragMoveEvent<ResizeColumn>, &mut Window, &mut App) + 'static {
    let list = list.clone();
    move |event, _, cx| {
        let ResizeColumn(dragged) = *event.drag(cx);
        let bounds = event.bounds;
        if dragged == column {
            let width = f32::from(event.event.position.x - bounds.left());
            list.update(cx, |list, cx| list.resize_column(column, Some(width), cx));
        } else if column == TrackColumn::Title {
            let width = f32::from(bounds.size.width);
            list.update(cx, |list, _| list.note_title_width(width));
        }
    }
}
