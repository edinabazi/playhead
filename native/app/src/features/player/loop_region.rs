//! The loop drawn over the waveform (`LoopRegion.tsx`): a tinted band with grabbable edges and a
//! button that clears it.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, relative, Entity, IntoElement, MouseButton, ParentElement, Styled,
};
use playhead_model::format;
use playhead_model::playback_loop::{LoopDrag, PlaybackLoop};

use crate::stores::PlaybackStore;
use crate::theme;
use crate::widgets::icon::{icon, Icon};

/// What a drag on the waveform is doing to the loop, and where a new loop began.
pub type DragState = Rc<Cell<Option<(LoopDrag, f64)>>>;

fn edge(id: &'static str, kind: LoopDrag, drag: &DragState) -> impl IntoElement {
    let drag = drag.clone();
    div()
        .id(id)
        .absolute()
        .top_0()
        .bottom_0()
        .w(px(8.0))
        .when(kind == LoopDrag::Start, |edge| edge.left(px(-5.0)))
        .when(kind == LoopDrag::End, |edge| edge.right(px(-5.0)))
        .cursor_ew_resize()
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            drag.set(Some((kind, 0.0)));
            cx.stop_propagation();
        })
}

pub fn overlay(
    section: PlaybackLoop,
    duration: f64,
    drag: &DragState,
    playback: &Entity<PlaybackStore>,
) -> impl IntoElement {
    let left = (section.start / duration).clamp(0.0, 1.0) as f32;
    let width = ((section.end - section.start) / duration).clamp(0.0, 1.0) as f32;
    let playback = playback.clone();
    let title = format!(
        "Looping {}–{} · Click to clear",
        format::duration(section.start),
        format::duration(section.end)
    );
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(relative(left))
        .w(relative(width))
        .border_x_2()
        .border_color(theme::primary_alpha(0.8))
        .bg(theme::primary_alpha(0.15))
        .child(edge("loop-start", LoopDrag::Start, drag))
        .child(edge("loop-end", LoopDrag::End, drag))
        .child(
            div()
                .id("loop-clear")
                .absolute()
                .top(px(4.0))
                .right(px(4.0))
                .size(px(16.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(theme::black(0.6))
                .hover(|button| button.bg(theme::black(0.8)))
                .cursor_pointer()
                .child(icon(Icon::X, 10.0, theme::primary()))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(title.clone()).build(window, cx)
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, _, cx| {
                    playback.update(cx, |playback, cx| playback.set_section(None, cx))
                }),
        )
}
