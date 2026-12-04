//! `NowPlayingBars`: four primary-coloured bars beside the playing track, moving through
//! Electron's keyframes ten times a second while the window is active.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Instant;

use gpui_kit::{div, prelude::*, px, App, Context, IntoElement, RenderOnce, Styled, Task, Window};
use playhead_model::bars::{self, BarPose, DELAYS, TICK};

use crate::theme;

const HEIGHTS: [f32; 4] = [5.0, 10.0, 7.0, 13.0];

/// Seconds on the clock every set of bars shares, so they move together.
fn clock() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// The time to draw the bars at: none in the background, where they rest.
pub fn bars_time(window: &Window) -> Option<f64> {
    window.is_window_active().then(clock)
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
            .gap(px(1.5))
            .children(self.heights.into_iter().zip(DELAYS).map(|(height, delay)| {
                let BarPose { scale, opacity } = match time {
                    Some(time) => bars::sample(time, delay),
                    None => bars::resting(delay),
                };
                div()
                    .w(px(2.0))
                    .h(px(height * scale))
                    .rounded(px(1.0))
                    .opacity(opacity)
                    .bg(theme::primary())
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
        if !run {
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
                        if !still(view, cx) {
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
