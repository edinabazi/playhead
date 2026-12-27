//! The loop drawn over the waveform (`LoopRegion.tsx`): a tinted band with grabbable edges and a
//! button that clears it.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    canvas, div, prelude::*, px, relative, Entity, IntoElement, MouseButton, ParentElement, Styled,
};
use playhead_model::format;
use playhead_model::playback_loop::{LoopDrag, PlaybackLoop};

use crate::stores::PlaybackStore;
use crate::theme;
use crate::widgets::icon::{icon, Icon};

/// What a drag on the waveform is doing to the loop, and where a new loop began.
pub type DragState = Rc<Cell<Option<(LoopDrag, f64)>>>;

/// An edge's grab area, reaching 5 px out past the band.
const EDGE_WIDTH: f32 = 8.0;
const EDGE_OUTSET: f32 = 5.0;
/// The band: an ink edge and an ink tint.
const EDGE_ALPHA: f32 = 0.8;
const BAND_ALPHA: f32 = 0.15;
/// The clear button in the band's top-right corner.
const CLEAR: f32 = 16.0;
const CLEAR_ICON: f32 = 10.0;
const CLEAR_ALPHA: f32 = 0.8;

fn edge(id: &'static str, kind: LoopDrag, drag: &DragState) -> impl IntoElement {
    let drag = drag.clone();
    div()
        .id(id)
        .absolute()
        .top_0()
        .bottom_0()
        .w(px(EDGE_WIDTH))
        .when(kind == LoopDrag::Start, |edge| edge.left(px(-EDGE_OUTSET)))
        .when(kind == LoopDrag::End, |edge| edge.right(px(-EDGE_OUTSET)))
        .cursor_ew_resize()
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            drag.set(Some((kind, 0.0)));
            cx.stop_propagation();
        })
}

pub(crate) fn band(section: PlaybackLoop, duration: f64) -> gpui_kit::Div {
    let left = (section.start / duration).clamp(0.0, 1.0) as f32;
    let width = ((section.end - section.start) / duration).clamp(0.0, 1.0) as f32;
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(relative(left))
        .w(relative(width))
        .border_x_2()
        .border_color(theme::alpha(theme::brand(), EDGE_ALPHA))
        .bg(theme::alpha(theme::brand(), BAND_ALPHA))
        .child(
            canvas(
                |bounds, window, cx| {
                    #[cfg(target_os = "macos")]
                    {
                        use crate::window::native_layers::{self, WaveformCutout};
                        use gpui_kit::{point, size, Bounds};
                        let mask = window.content_mask().bounds;
                        let left = Bounds::new(bounds.origin, size(px(2.0), bounds.size.height))
                            .intersect(&mask);
                        let right = Bounds::new(
                            point(bounds.right() - px(2.0), bounds.origin.y),
                            size(px(2.0), bounds.size.height),
                        )
                        .intersect(&mask);
                        native_layers::host(window, cx).update(cx, |host, _| {
                            if !left.is_empty() {
                                host.add_waveform_cutout(WaveformCutout {
                                    bounds: left,
                                    opacity: 1.0,
                                    corner_radii: [0.0; 4],
                                });
                            }
                            if !right.is_empty() {
                                host.add_waveform_cutout(WaveformCutout {
                                    bounds: right,
                                    opacity: 1.0,
                                    corner_radii: [0.0; 4],
                                });
                            }
                        });
                    }
                    #[cfg(not(target_os = "macos"))]
                    let _ = (bounds, window, cx);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
}

pub fn overlay(
    section: PlaybackLoop,
    bars: Option<String>,
    duration: f64,
    drag: &DragState,
    playback: &Entity<PlaybackStore>,
) -> impl IntoElement {
    let playback = playback.clone();
    let length = bars.map(|bars| format!(" · {bars}")).unwrap_or_default();
    let title = format!(
        "Looping {}–{}{length} · Click to clear",
        format::duration(section.start),
        format::duration(section.end)
    );
    band(section, duration)
        .child(edge("loop-start", LoopDrag::Start, drag))
        .child(edge("loop-end", LoopDrag::End, drag))
        .child(
            div()
                .id("loop-clear")
                .absolute()
                .top(px(theme::SPACE_2))
                .right(px(theme::SPACE_2))
                .size(px(CLEAR))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(theme::alpha(theme::brand(), CLEAR_ALPHA))
                .hover(|button| button.bg(theme::brand()))
                .child(icon(Icon::X, CLEAR_ICON, theme::on_brand()))
                .child(crate::window::native_layers::waveform_cutout([
                    CLEAR * 0.5; 4
                ]))
                .map(|button| crate::widgets::tooltip::component_tooltip(button, title))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, _, cx| {
                    playback.update(cx, |playback, cx| playback.set_section(None, cx))
                }),
        )
}
