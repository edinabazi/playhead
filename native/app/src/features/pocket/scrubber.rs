//! The pocket player's progress: a short waveform with the played part in ink and a brand
//! playhead, or a hairline with a dot while the track has no waveform yet. Click or drag seeks.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    canvas, div, fill, point, prelude::*, px, size, App, Bounds, Entity, IntoElement, MouseButton,
    ParentElement, Pixels, RenderOnce, Styled, Window,
};
use playhead_model::waveform::Waveform;

use crate::stores::PlaybackStore;
use crate::theme;

const BAR: f32 = 2.0;
const GAP: f32 = 1.5;
const CURSOR: f32 = 2.0;
/// The hairline and its dot, without a waveform.
const LINE: f32 = 3.0;
const DOT: f32 = 9.0;

#[derive(IntoElement)]
pub struct Scrubber {
    pub waveform: Option<Arc<Waveform>>,
    pub progress: f32,
    pub height: f32,
    pub enabled: bool,
    pub playback: Entity<PlaybackStore>,
}

fn paint_bars(bounds: Bounds<Pixels>, waveform: &Waveform, progress: f32, window: &mut Window) {
    let width = f32::from(bounds.size.width).max(BAR);
    let height = f32::from(bounds.size.height);
    let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let middle = top + height / 2.0;
    let count = ((width + GAP) / (BAR + GAP)).floor().max(1.0) as usize;
    let played = progress * width;
    for (index, &peak) in waveform.columns_cached(count).iter().enumerate() {
        let offset = index as f32 * (BAR + GAP);
        let half = (peak * (height / 2.0 - 1.0)).max(1.0);
        let color = if offset + BAR / 2.0 < played {
            theme::ink()
        } else {
            theme::line_strong()
        };
        window.paint_quad(
            fill(
                Bounds::new(
                    point(px(left + offset), px(middle - half)),
                    size(px(BAR), px(half * 2.0)),
                ),
                color,
            )
            .corner_radii(px(BAR / 2.0)),
        );
    }
    let cursor = played.clamp(0.0, width - CURSOR);
    window.paint_quad(
        fill(
            Bounds::new(
                point(px(left + cursor), px(top)),
                size(px(CURSOR), px(height)),
            ),
            theme::brand(),
        )
        .corner_radii(px(CURSOR / 2.0)),
    );
}

fn paint_line(bounds: Bounds<Pixels>, progress: f32, enabled: bool, window: &mut Window) {
    let width = f32::from(bounds.size.width);
    let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let middle = top + f32::from(bounds.size.height) / 2.0;
    let line = |x: f32, w: f32, color| {
        fill(
            Bounds::new(point(px(x), px(middle - LINE / 2.0)), size(px(w), px(LINE))),
            color,
        )
        .corner_radii(px(LINE / 2.0))
    };
    window.paint_quad(line(left, width, theme::line_strong()));
    if !enabled {
        return;
    }
    let played = progress * width;
    window.paint_quad(line(left, played, theme::ink()));
    let dot_x = (left + played - DOT / 2.0).clamp(left, left + width - DOT);
    window.paint_quad(
        fill(
            Bounds::new(
                point(px(dot_x), px(middle - DOT / 2.0)),
                size(px(DOT), px(DOT)),
            ),
            theme::ink(),
        )
        .corner_radii(px(DOT / 2.0)),
    );
}

fn fraction(bounds: &Cell<Bounds<Pixels>>, x: Pixels) -> f64 {
    let bounds = bounds.get();
    let width = f32::from(bounds.size.width);
    if width <= 0.0 {
        return 0.0;
    }
    (f32::from(x - bounds.origin.x) / width).clamp(0.0, 1.0) as f64
}

impl RenderOnce for Scrubber {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let (paint_at, down_at, move_at) = (bounds.clone(), bounds.clone(), bounds);
        let (progress, enabled) = (self.progress, self.enabled);
        let waveform = self.waveform.filter(|waveform| !waveform.is_empty());
        let (down, moved) = (self.playback.clone(), self.playback);
        div()
            .id("pocket-scrubber")
            .relative()
            .w_full()
            .h(px(self.height))
            .child(
                canvas(
                    move |bounds, _, _| paint_at.set(bounds),
                    move |bounds, _, window, _| match (&waveform, enabled) {
                        (Some(waveform), true) => paint_bars(bounds, waveform, progress, window),
                        _ => paint_line(bounds, progress, enabled, window),
                    },
                )
                .size_full(),
            )
            .when(enabled, |strip| {
                strip
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                        let at = fraction(&down_at, event.position.x);
                        down.update(cx, |playback, cx| playback.seek_fraction(at, cx));
                    })
                    .on_mouse_move(move |event, _, cx| {
                        if event.pressed_button == Some(MouseButton::Left) {
                            let at = fraction(&move_at, event.position.x);
                            moved.update(cx, |playback, cx| playback.seek_fraction(at, cx));
                        }
                    })
            })
    }
}
