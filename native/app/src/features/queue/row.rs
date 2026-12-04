//! One queue row (`QueueRow` in `QueuePanel.tsx`): cover, title and artist, a remove button on
//! hover, and the drop line while another row is dragged over it.

use gpui_kit::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, DragMoveEvent, FontWeight, IntoElement,
    MouseButton, ParentElement, SharedString, Styled,
};
use playhead_model::list::DropEdge;
use playhead_model::queue;
use playhead_model::records::LibraryTrack;
use playhead_model::settings::QueueItem;

use super::drag::QueueDrag;
use super::panel::QueuePanel;
use crate::theme;
use crate::widgets::artwork::Artwork;
use crate::widgets::now_playing::NowPlayingBars;
use crate::widgets::{icon::icon, Icon};

pub const ROW_HEIGHT: f32 = 56.0;

fn drop_line(edge: DropEdge) -> impl IntoElement {
    div()
        .absolute()
        .left(px(8.0))
        .right(px(8.0))
        .h(px(2.0))
        .rounded_full()
        .bg(theme::primary())
        .map(|line| match edge {
            DropEdge::Before => line.top(px(-1.0)),
            DropEdge::After => line.bottom(px(-1.0)),
        })
}

impl QueuePanel {
    pub(super) fn row(
        &self,
        item: &QueueItem,
        track: &LibraryTrack,
        now_playing: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = item.id.clone();
        let group = SharedString::from(format!("queue-row-{id}"));
        let dragging = self.dragging.as_deref() == Some(id.as_str());
        let drop = self
            .drop
            .as_ref()
            .filter(|(target, _)| *target == id)
            .map(|(_, edge)| *edge);
        let cover = div()
            .relative()
            .flex_none()
            .child(Artwork::small(track))
            .when(now_playing, |cover| {
                cover.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.0))
                        .bg(theme::black(0.38))
                        .child(NowPlayingBars::large()),
                )
            });
        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .child(
                div()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(14.0 * 1.18))
                    .truncate()
                    .child(track.title.clone()),
            )
            .child(
                div()
                    .mt(px(2.0))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .line_height(px(13.0 * 1.25))
                    .text_color(theme::text_secondary())
                    .truncate()
                    .child(track.artist.clone()),
            );
        let play_id = id.clone();
        let mut row = div()
            .id(SharedString::from(format!("queue-{id}")))
            .group(group.clone())
            .relative()
            .w_full()
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(12.0))
            .px(px(10.0))
            .rounded(px(16.0))
            .hover(|style| style.bg(theme::surface_hover()))
            .when(dragging, |row| row.opacity(0.35))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() >= 2 {
                    let id = play_id.clone();
                    this.playback
                        .update(cx, |playback, cx| playback.play_queue_item(&id, cx));
                }
            }))
            .child(cover)
            .child(text);
        if now_playing {
            return row.into_any_element();
        }
        let (remove_id, drag_id, move_id, drop_id) = (id.clone(), id.clone(), id.clone(), id);
        let panel = cx.entity().downgrade();
        let drag = QueueDrag {
            item_id: drag_id.clone(),
            title: track.title.clone().into(),
        };
        row = row
            .on_drag(drag, move |drag, _, _, cx| {
                let id = drag.item_id.clone();
                panel
                    .update(cx, |panel, cx| {
                        panel.dragging = Some(id);
                        cx.notify();
                    })
                    .ok();
                cx.new(|_| drag.clone())
            })
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<QueueDrag>, _, cx| {
                    if !event.bounds.contains(&event.event.position) {
                        return;
                    }
                    let edge = queue::drop_edge(
                        f32::from(event.bounds.origin.y),
                        f32::from(event.bounds.size.height),
                        f32::from(event.event.position.y),
                    );
                    let wanted = Some((move_id.clone(), edge));
                    if this.drop != wanted {
                        this.drop = wanted;
                        cx.notify();
                    }
                }),
            )
            .on_drop(cx.listener(move |this, drag: &QueueDrag, _, cx| {
                let edge = this
                    .drop
                    .take()
                    .filter(|(target, _)| *target == drop_id)
                    .map_or(DropEdge::Before, |(_, edge)| edge);
                this.dragging = None;
                let (moving, target) = (vec![drag.item_id.clone()], drop_id.clone());
                this.playback.update(cx, |playback, cx| {
                    playback.reorder_queue(&moving, &target, edge, cx)
                });
                cx.notify();
            }))
            .children(drop.map(drop_line))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(px(8.0))
                    .flex()
                    .items_center()
                    .opacity(0.0)
                    .group_hover(group, |style| style.opacity(1.0))
                    .child(
                        div()
                            .id("remove")
                            .size(px(24.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .text_color(theme::text_secondary())
                            .hover(|style| style.bg(theme::white(0.14)))
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                let id = remove_id.clone();
                                this.playback
                                    .update(cx, |playback, cx| playback.remove_from_queue(&id, cx));
                            }))
                            .child(icon(Icon::X, 15.0, theme::text_secondary())),
                    ),
            );
        row.into_any_element()
    }
}
