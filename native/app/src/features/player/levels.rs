//! The LED level meters at the top of the player (`LevelsPanel.tsx`): two rows of segments that
//! follow the engine's peaks with the model's ballistics, and the dB scale between them.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{
    canvas, div, fill, point, prelude::*, px, rgb, size, Bounds, Context, Entity, Hsla,
    IntoElement, ParentElement, Pixels, Render, Styled, Task, Window,
};
use playhead_model::levels::{self, Channel, Layout};

use crate::stores::PlaybackStore;
use crate::theme;

const FRAME: Duration = Duration::from_millis(33);
const UNLIT_ALPHA: f32 = 0.12;
const LABELS: [&str; 2] = ["L", "R"];
/// The panel's corners, and a segment's corners and halo (which stands in for the canvas glow).
const PANEL_RADIUS: f32 = 10.0;
const SEGMENT_RADIUS: f32 = 1.5;
const HALO: f32 = 1.5;
const HALO_RADIUS: f32 = 3.0;
const HALO_ALPHA: f32 = 0.28;
/// Labels: 11 px mono on a 12 px line, the dB marks centred in 24 px, L and R 8 px in.
const LABEL_TEXT: f32 = 11.0;
const LABEL_LINE: f32 = 12.0;
const LABEL_WIDTH: f32 = 24.0;
const LABEL_INSET: f32 = 8.0;

pub struct LevelsMeter {
    playback: Entity<PlaybackStore>,
    channels: [Channel; 2],
    started: Instant,
    last: f64,
    /// The width the meter was last painted at; the labels follow it.
    width: Rc<Cell<f32>>,
    visible: bool,
    task: Option<Task<()>>,
}

impl LevelsMeter {
    pub fn new(playback: Entity<PlaybackStore>, cx: &mut Context<Self>) -> Self {
        cx.observe(&playback, |this, playback, cx| {
            if this.visible && playback.read(cx).status().playing {
                this.ensure_running(cx);
            }
        })
        .detach();
        Self {
            playback,
            channels: [Channel::default(); 2],
            started: Instant::now(),
            last: 0.0,
            width: Rc::new(Cell::new(0.0)),
            visible: false,
            task: None,
        }
    }

    /// Shows or hides the meter panel; when hidden no background frame timer runs.
    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.visible = visible;
        if visible {
            if self.playback.read(cx).status().playing
                || !self.channels.iter().all(Channel::at_rest)
            {
                self.ensure_running(cx);
            }
        } else {
            self.reset();
        }
    }

    /// Runs the frame loop while visible and something plays or the meters are still falling.
    pub fn ensure_running(&mut self, cx: &mut Context<Self>) {
        if !self.visible || self.task.is_some() {
            return;
        }
        self.last = self.started.elapsed().as_secs_f64();
        self.task = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(FRAME).await;
            let keep = this.update(cx, |this, cx| this.frame(cx)).unwrap_or(false);
            if !keep {
                let _ = this.update(cx, |this, _| this.task = None);
                break;
            }
        }));
    }

    /// Clears the meters when the panel closes, as Electron does.
    pub fn reset(&mut self) {
        self.channels = [Channel::default(); 2];
        self.task = None;
    }

    fn frame(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.visible {
            return false;
        }
        let now = self.started.elapsed().as_secs_f64();
        let delta = now - self.last;
        self.last = now;
        let pb = self.playback.read(cx);
        let status = pb.status();
        let playing = status.playing;
        let (live_left, live_right, _) = pb.take_peaks();
        let peaks = [live_left.max(status.peak_left), live_right.max(status.peak_right)];
        let before = self.channels;
        for (channel, peak) in self.channels.iter_mut().zip(peaks) {
            *channel = channel.step(playing.then_some(peak as f64), now, delta);
        }
        if self.channels != before {
            cx.notify();
        }
        playing || !self.channels.iter().all(Channel::at_rest)
    }
}

fn segment_color(index: usize, count: usize, alpha: f32) -> Hsla {
    let mut color: Hsla = rgb(levels::segment_color(index, count)).into();
    color.a = alpha;
    color
}

fn paint(bounds: Bounds<Pixels>, channels: [Channel; 2], window: &mut Window) {
    let origin = bounds.origin;
    let layout: Layout = levels::layout(f32::from(bounds.size.width));
    let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));
    window.paint_quad(
        fill(
            Bounds::new(
                at(layout.panel_x, 0.0),
                size(px(layout.panel_width), px(levels::METER_HEIGHT)),
            ),
            theme::frame(),
        )
        .corner_radii(px(PANEL_RADIUS)),
    );
    let count = layout.segment_count;
    for (row, channel) in channels.iter().enumerate() {
        let top = layout.row_tops[row];
        let lit = channel.lit_segments(count);
        let hold = channel.hold_segment(count);
        for index in 0..count {
            let on = index < lit || hold == Some(index);
            let x = layout.segment_x(index);
            if on {
                window.paint_quad(
                    fill(
                        Bounds::new(
                            at(x - HALO, top - HALO),
                            size(
                                px(layout.segment_width + 2.0 * HALO),
                                px(levels::SEGMENT_HEIGHT + 2.0 * HALO),
                            ),
                        ),
                        segment_color(index, count, HALO_ALPHA),
                    )
                    .corner_radii(px(HALO_RADIUS)),
                );
            }
            let alpha = if on { 1.0 } else { UNLIT_ALPHA };
            window.paint_quad(
                fill(
                    Bounds::new(
                        at(x, top),
                        size(px(layout.segment_width), px(levels::SEGMENT_HEIGHT)),
                    ),
                    segment_color(index, count, alpha),
                )
                .corner_radii(px(SEGMENT_RADIUS)),
            );
        }
    }
}

impl Render for LevelsMeter {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let channels = self.channels;
        let width = self.width.clone();
        let layout = levels::layout(width.get());
        let measured = width.get() > 0.0;
        let label = |text: String, x: f32, y: f32, centered: bool| {
            div()
                .absolute()
                .top(px(y - LABEL_LINE / 2.0))
                .left(px(if centered { x - LABEL_WIDTH / 2.0 } else { x }))
                .when(centered, |label| {
                    label.w(px(LABEL_WIDTH)).flex().justify_center()
                })
                .text_size(px(LABEL_TEXT))
                .line_height(px(LABEL_LINE))
                .font_family(theme::mono_family())
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .text_color(theme::muted())
                .child(text)
        };
        let mut labels = Vec::new();
        if measured {
            for (row, text) in LABELS.iter().enumerate() {
                let y = layout.row_tops[row] + levels::SEGMENT_HEIGHT / 2.0;
                labels.push(label(
                    text.to_string(),
                    layout.panel_x + LABEL_INSET,
                    y,
                    false,
                ));
            }
            for (db, x) in layout.scale() {
                labels.push(label(db.to_string(), x, levels::METER_HEIGHT / 2.0, true));
            }
        }
        div()
            .id("levels")
            .relative()
            .flex_none()
            .w_full()
            .h(px(levels::METER_HEIGHT))
            .child(
                canvas(
                    move |bounds, window, _| {
                        let painted = f32::from(bounds.size.width);
                        if (width.get() - painted).abs() > 0.5 {
                            width.set(painted);
                            window.refresh();
                        }
                    },
                    move |bounds, _, window, _| paint(bounds, channels, window),
                )
                .absolute()
                .inset_0(),
            )
            .child(div().absolute().inset_0().children(labels))
    }
}
