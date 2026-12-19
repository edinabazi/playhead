//! One queue row (`QueueRow` in `QueuePanel.tsx`): cover, title and artist, a remove button on
//! hover, and the drop line while another row is dragged over it.

use gpui_kit::{
    canvas, div, prelude::*, px, AnyElement, Bounds, ClickEvent, Context, DragMoveEvent,
    IntoElement, MouseButton, ParentElement, Pixels, Point, SharedString, Styled,
};
use playhead_model::list::DropEdge;
use playhead_model::queue;
use playhead_model::records::LibraryTrack;
use playhead_model::settings::QueueItem;

use super::drag::QueueDrag;
use super::panel::QueuePanel;
use crate::features::tracks::DraggedTracks;
use crate::stores::playback::QueuePosition;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::artwork::{self, Artwork};
use crate::widgets::drop_line::drop_line;
use crate::widgets::now_playing::NowPlayingBars;
use crate::widgets::{icon::icon, Icon};

/// A row being dragged dims to this.
const DRAGGING_OPACITY: f32 = 0.35;

pub const ROW_HEIGHT: f32 = 56.0;
/// The remove button, laid over a row's right end on hover.
const REMOVE: f32 = 24.0;
const REMOVE_ICON: f32 = 14.0;
/// The button's inset from the row's right edge.
const REMOVE_INSET: f32 = theme::SPACE_3;
/// On hover the text stops this far short of its usual end, so it truncates before the button
/// instead of running under it. Away from the pointer it uses the whole row.
const REMOVE_CLEARANCE: f32 = REMOVE_INSET + REMOVE - theme::SPACE_4 + theme::SPACE_2;

impl QueuePanel {
    /// A queue row or tracks from the list are over `id`'s upper or lower half, or have left it.
    fn drag_over(
        &mut self,
        id: &str,
        bounds: Bounds<Pixels>,
        pointer: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if !bounds.contains(&pointer) {
            if self.drop.as_ref().is_some_and(|(target, _)| target == id) {
                self.drop = None;
                cx.notify();
            }
            return;
        }
        let edge = queue::drop_edge(
            f32::from(bounds.origin.y),
            f32::from(bounds.size.height),
            f32::from(pointer.y),
        );
        let wanted = Some((id.to_string(), edge));
        if self.drop != wanted {
            self.drop = wanted;
            cx.notify();
        }
    }

    /// Where a drop on `id` lands, as last drawn.
    fn take_drop_edge(&mut self, id: &str) -> DropEdge {
        self.dragging = None;
        self.drop
            .take()
            .filter(|(target, _)| target == id)
            .map_or(DropEdge::Before, |(_, edge)| edge)
    }

    pub(super) fn row(
        &self,
        item: &QueueItem,
        track: &LibraryTrack,
        now_playing: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = item.id.clone();
        let hovered = !now_playing && self.hovered.as_deref() == Some(id.as_str());
        let dragging = self.dragging.as_deref() == Some(id.as_str());
        let drop = self
            .drop
            .as_ref()
            .filter(|(target, _)| *target == id)
            .map(|(_, edge)| *edge);
        let playing = self.playback.read(cx).is_playing();
        let use_native_bars = now_playing
            && crate::window::native_layers::SUPPORTED
            && playing
            && !crate::widgets::motion::reduced(cx);
        let active_bars = self.active_bars.clone();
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
                        .rounded(px(artwork::SMALL_RADIUS))
                        .bg(theme::scrim())
                        .child(if use_native_bars {
                            canvas(
                                move |bounds, window, _| {
                                    active_bars.set(bounds, window.content_mask().bounds);
                                },
                                |_, _, _, _| {},
                            )
                            .size(px(20.0))
                            .into_any_element()
                        } else {
                            NowPlayingBars::large(playing.then_some(self.bars_time).flatten())
                                .into_any_element()
                        }),
                )
            });
        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .when(hovered, |text| text.pr(px(REMOVE_CLEARANCE)))
            .child(
                div()
                    .text_style(if now_playing {
                        TextStyle::BodyMedium
                    } else {
                        TextStyle::Body
                    })
                    .text_color(theme::ink())
                    .truncate()
                    .child(track.title.clone()),
            )
            .child(
                div()
                    .text_style(TextStyle::Footnote)
                    .text_color(theme::muted())
                    .truncate()
                    .child(track.artist.clone()),
            );
        let play_id = id.clone();
        let mut row = div()
            .id(SharedString::from(format!("queue-{id}")))
            .relative()
            .w_full()
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(theme::SPACE_5))
            .px(px(theme::SPACE_4))
            .rounded(px(theme::RADIUS_MD))
            .hover(|style| style.bg(theme::hover_tint()))
            .when(dragging, |row| row.opacity(DRAGGING_OPACITY))
            .on_hover(cx.listener({
                let id = id.clone();
                move |this, hovering: &bool, _, cx| {
                    // Leaving a row clears it only if the pointer hasn't already reached another.
                    let mine = this.hovered.as_deref() == Some(id.as_str());
                    if *hovering && !mine {
                        this.hovered = Some(id.clone());
                        cx.notify();
                    } else if !*hovering && mine {
                        this.hovered = None;
                        cx.notify();
                    }
                }
            }))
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
            // Drops on the playing item go nowhere, rather than to the end of the queue.
            return row
                .on_drop(|_: &QueueDrag, _, _| {})
                .on_drop(|_: &DraggedTracks, _, _| {})
                .into_any_element();
        }
        let (remove_id, drag_id) = (id.clone(), id.clone());
        let (move_id, tracks_move_id) = (id.clone(), id.clone());
        let (drop_id, tracks_drop_id) = (id.clone(), id);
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
                    this.drag_over(&move_id, event.bounds, event.event.position, cx)
                }),
            )
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DraggedTracks>, _, cx| {
                    this.drag_over(&tracks_move_id, event.bounds, event.event.position, cx)
                }),
            )
            .on_drop(cx.listener(move |this, drag: &QueueDrag, _, cx| {
                let edge = this.take_drop_edge(&drop_id);
                let (moving, target) = (vec![drag.item_id.clone()], drop_id.clone());
                this.playback.update(cx, |playback, cx| {
                    playback.reorder_queue(&moving, &target, edge, cx)
                });
                cx.notify();
            }))
            .on_drop(cx.listener(move |this, dragged: &DraggedTracks, _, cx| {
                let edge = this.take_drop_edge(&tracks_drop_id);
                let position = QueuePosition::At(tracks_drop_id.clone(), edge);
                this.playback.update(cx, |playback, cx| {
                    playback.add_to_queue(&dragged.ids, position, cx)
                });
                cx.notify();
            }))
            .children(drop.map(|edge| drop_line(edge, theme::SPACE_3)))
            .when(hovered, |row| {
                row.child(
                    div()
                        .id("remove")
                        .absolute()
                        .right(px(REMOVE_INSET))
                        .top(px((ROW_HEIGHT - REMOVE) / 2.0))
                        .size(px(REMOVE))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(theme::RADIUS_FULL))
                        .hover(|style| style.bg(theme::hover_tint()))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            let id = remove_id.clone();
                            this.playback
                                .update(cx, |playback, cx| playback.remove_from_queue(&id, cx));
                        }))
                        .child(icon(Icon::X, REMOVE_ICON, theme::muted())),
                )
            });
        row.into_any_element()
    }
}
