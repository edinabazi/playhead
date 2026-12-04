//! The waveform strip (wavesurfer in Electron): one bar per pixel from the cached peaks, played
//! part in the foreground colour, a 2 px primary cursor, click or drag to seek, and markers.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    canvas, div, fill, point, prelude::*, px, size, App, Bounds, Entity, IntoElement, MouseButton,
    ParentElement, Pixels, RenderOnce, Styled, Window,
};
use playhead_model::records::TrackMarker;
use playhead_model::waveform::Waveform;

use playhead_model::playback_loop::{LoopDrag, PlaybackLoop};

use super::loop_region::{self, DragState};
use crate::stores::PlaybackStore;
use crate::theme;

pub const WAVEFORM_HEIGHT: f32 = 74.0;

#[derive(IntoElement)]
pub struct WaveformStrip {
    pub waveform: Option<Arc<Waveform>>,
    pub progress: f32,
    pub markers: Vec<TrackMarker>,
    pub duration: f64,
    pub loading: bool,
    pub has_track: bool,
    pub section: Option<PlaybackLoop>,
    pub drag: DragState,
    pub playback: Entity<PlaybackStore>,
}

fn paint_bars(bounds: Bounds<Pixels>, waveform: &Waveform, progress: f32, window: &mut Window) {
    let width = f32::from(bounds.size.width).floor().max(1.0) as usize;
    let height = f32::from(bounds.size.height);
    let middle = f32::from(bounds.origin.y) + height / 2.0;
    let played_until = progress * width as f32;
    for (column, peak) in waveform.columns(width).into_iter().enumerate() {
        let half = (peak * height / 2.0).max(0.5);
        let x = f32::from(bounds.origin.x) + column as f32;
        let color = if (column as f32) < played_until {
            theme::foreground()
        } else {
            theme::text_secondary()
        };
        window.paint_quad(fill(
            Bounds::new(
                point(px(x), px(middle - half)),
                size(px(1.0), px(half * 2.0)),
            ),
            color,
        ));
    }
    let cursor = f32::from(bounds.origin.x) + played_until.min(width as f32 - 2.0).max(0.0);
    window.paint_quad(fill(
        Bounds::new(
            point(px(cursor), bounds.origin.y),
            size(px(2.0), bounds.size.height),
        ),
        theme::primary(),
    ));
}

fn fraction(bounds: &Cell<Bounds<Pixels>>, x: Pixels) -> f64 {
    let bounds = bounds.get();
    let width = f32::from(bounds.size.width);
    if width <= 0.0 {
        return 0.0;
    }
    (f32::from(x - bounds.origin.x) / width).clamp(0.0, 1.0) as f64
}

impl RenderOnce for WaveformStrip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let paint_bounds = bounds.clone();
        let progress = self.progress;
        let strip = div()
            .relative()
            .h(px(WAVEFORM_HEIGHT))
            .w_full()
            .rounded(px(20.0))
            .overflow_hidden();
        let Some(waveform) = self.waveform.filter(|waveform| !waveform.is_empty()) else {
            return strip
                .child(empty_state(self.has_track && self.loading))
                .into_any_element();
        };
        let (down, moved, up) = (
            self.playback.clone(),
            self.playback.clone(),
            self.drag.clone(),
        );
        let (down_bounds, drag_bounds) = (bounds.clone(), bounds.clone());
        let (down_drag, move_drag) = (self.drag.clone(), self.drag.clone());
        let duration = self.duration;
        let section = self.section.filter(|_| duration > 0.0);
        let markers = self
            .markers
            .iter()
            .filter(|_| self.duration > 0.0)
            .map(|marker| {
                let left = (marker.time / self.duration).clamp(0.0, 1.0) as f32;
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(gpui_kit::relative(left))
                    .w(px(2.0))
                    .bg(theme::marker_color(marker.color))
            });
        strip
            .id("waveform")
            .cursor_pointer()
            .child(
                canvas(
                    move |bounds, _, _| paint_bounds.set(bounds),
                    move |bounds, _, window, _| paint_bars(bounds, &waveform, progress, window),
                )
                .size_full(),
            )
            .children(markers)
            .children(
                section.map(|section| {
                    loop_region::overlay(section, duration, &self.drag, &self.playback)
                }),
            )
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                let at = fraction(&down_bounds, event.position.x);
                // Shift-drag draws a loop; a plain press seeks.
                if event.modifiers.shift && duration > 0.0 {
                    down_drag.set(Some((LoopDrag::Create, at * duration)));
                } else {
                    down.update(cx, |playback, cx| playback.seek_fraction(at, cx));
                }
            })
            .on_mouse_move(move |event, _, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    move_drag.set(None);
                    return;
                }
                let at = fraction(&drag_bounds, event.position.x);
                match move_drag.get() {
                    Some((kind, anchor)) => moved.update(cx, |playback, cx| {
                        let next = PlaybackLoop::dragged(
                            playback.section(),
                            kind,
                            anchor,
                            at * duration,
                            duration,
                        );
                        if next.is_some() {
                            playback.set_section(next, cx);
                        }
                    }),
                    None => moved.update(cx, |playback, cx| playback.seek_fraction(at, cx)),
                }
            })
            .on_mouse_up(MouseButton::Left, move |_, _, _| up.set(None))
            .into_any_element()
    }
}

const SKELETON: [f32; 64] = [
    18., 24., 31., 42., 34., 49., 28., 38., 56., 46., 30., 41., 62., 36., 50., 26., 44., 58., 32.,
    47., 22., 39., 54., 35., 48., 27., 43., 60., 33., 51., 24., 37., 55., 31., 45., 64., 38., 52.,
    29., 41., 57., 34., 49., 25., 40., 53., 30., 46., 59., 35., 50., 28., 42., 56., 32., 47., 23.,
    39., 54., 36., 48., 26., 44., 58.,
];

/// `WaveformEmptyState`: 64 faint skeleton bars, brighter while the waveform is being computed.
fn empty_state(loading: bool) -> impl IntoElement {
    let alpha = if loading { 0.25 * 0.6 } else { 0.25 * 0.24 };
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .px(px(20.0))
        .child(
            div()
                .flex()
                .w_full()
                .items_center()
                .justify_between()
                .children(SKELETON.map(|height| {
                    div()
                        .w(px(2.0))
                        .h(px((height * 0.58).max(8.0)))
                        .rounded_full()
                        .bg(theme::white(alpha))
                })),
        )
}
