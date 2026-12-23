//! `NowPlayingBars`: four primary-coloured bars beside the playing track, moving through
//! Electron's keyframes ten times a second while the window is active.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    div, fill, point, prelude::*, px, size, App, Bounds, Context, IntoElement, Pixels, RenderOnce,
    Styled, Task, Window,
};
use playhead_model::bars::{self, BarPose, DELAYS, TICK};

use crate::theme;

const HEIGHTS: [f32; 4] = [5.0, 10.0, 7.0, 13.0];
const LARGE_HEIGHTS: [f32; 4] = [6.0, 12.0, 8.0, 15.0];
/// Each bar's width and corner, and the gap between bars.
const BAR_WIDTH: f32 = 2.0;
const BAR_RADIUS: f32 = 1.0;
const BAR_GAP: f32 = 1.5;

/// The time to draw the bars at: consistent focused and unfocused, resting under Reduce Motion.
pub fn bars_time(_window: &Window, cx: &App) -> Option<f64> {
    (!super::motion::reduced(cx)).then(super::motion::now)
}

/// The time for bars that the window's native layers normally draw. Where those exist, GPUI only
/// steps in for bars that an overlay covers, and nothing redraws them on a beat: moving them on
/// whatever frame comes by made them stutter (#118), so they rest.
pub fn stand_in_time(window: &Window, cx: &App) -> Option<f64> {
    bars_time(window, cx).filter(|_| !crate::window::native_layers::SUPPORTED)
}

fn paint_bars_with(
    bounds: Bounds<Pixels>,
    heights: [f32; 4],
    time: Option<f64>,
    window: &mut Window,
) {
    let total_w = BAR_WIDTH * 4.0 + BAR_GAP * 3.0;
    let start_x = f32::from(bounds.origin.x) + (f32::from(bounds.size.width) - total_w) * 0.5;
    let mid_y = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
    let brand = theme::brand();
    for (index, (height, delay)) in heights.into_iter().zip(DELAYS).enumerate() {
        let BarPose { scale, opacity } = match time {
            Some(time) => bars::sample(time, delay),
            None => bars::resting(delay),
        };
        let h = height * scale;
        let x = start_x + index as f32 * (BAR_WIDTH + BAR_GAP);
        window.paint_quad(
            fill(
                Bounds::new(point(px(x), px(mid_y - h * 0.5)), size(px(BAR_WIDTH), px(h))),
                brand.opacity(opacity),
            )
            .corner_radii(px(BAR_RADIUS)),
        );
    }
}

/// Paints the 4 track-list bars directly as quads centered in `bounds`, used by the sibling
/// overlay so animating the active row's bars never invalidates `TrackList`'s view cache (#82).
pub fn paint_bars(bounds: Bounds<Pixels>, time: Option<f64>, window: &mut Window) {
    paint_bars_with(bounds, HEIGHTS, time, window);
}

/// Paints the 4 larger queue-panel bars directly as quads centered in `bounds`, used by the
/// sibling sidebar overlay when native Core Animation bars yield to an overlay.
pub fn paint_large_bars(bounds: Bounds<Pixels>, time: Option<f64>, window: &mut Window) {
    paint_bars_with(bounds, LARGE_HEIGHTS, time, window);
}

#[derive(IntoElement)]
pub struct NowPlayingBars {
    heights: [f32; 4],
    size: f32,
    time: Option<f64>,
}

impl NowPlayingBars {
    /// The track list's bars (`ActiveTrackIndicator`).
    pub fn new(time: Option<f64>) -> Self {
        Self {
            heights: HEIGHTS,
            size: 16.0,
            time,
        }
    }

    /// The taller bars over the queue's now-playing cover (`QueuePanel.tsx`).
    pub fn large(time: Option<f64>) -> Self {
        Self {
            heights: [6.0, 12.0, 8.0, 15.0],
            size: 20.0,
            time,
        }
    }
}

impl RenderOnce for NowPlayingBars {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let time = self.time;
        div()
            .flex()
            .size(px(self.size))
            .items_center()
            .justify_center()
            .gap(px(BAR_GAP))
            .children(self.heights.into_iter().zip(DELAYS).map(|(height, delay)| {
                let BarPose { scale, opacity } = match time {
                    Some(time) => bars::sample(time, delay),
                    None => bars::resting(delay),
                };
                div()
                    .w(px(BAR_WIDTH))
                    .h(px(height * scale))
                    .rounded(px(BAR_RADIUS))
                    .opacity(opacity)
                    .bg(theme::brand())
            }))
    }
}

/// Redraws a view showing bars ten times a second while `still` holds and the window is
/// active (`subscribeToNowPlayingTicks`).
#[derive(Default)]
pub struct BarsTicker {
    task: Option<Task<()>>,
    running: Rc<Cell<bool>>,
}

impl BarsTicker {
    pub fn keep<V: 'static>(
        &mut self,
        run: bool,
        window: &mut Window,
        cx: &mut Context<V>,
        still: impl Fn(&V, &App) -> bool + 'static,
    ) {
        if !run || super::motion::reduced(cx) {
            self.task = None;
            self.running.set(false);
            return;
        }
        if self.running.get() {
            return;
        }
        self.running.set(true);
        let running = self.running.clone();
        self.task = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let go = this
                    .update_in(cx, |view, window, cx| {
                        if !still(view, cx) || super::motion::reduced(cx) {
                            return false;
                        }
                        if window.is_window_active() {
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !go {
                    break;
                }
            }
            running.set(false);
        }));
    }
}
