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
use crate::window as frame;
use crate::window::native_layers::NativeLayerHost;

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
    /// The bounds the meter was last painted at; labels and tooltip overlap checks follow them.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    visible: bool,
    /// True when the meter strip is settled at full height/opacity and may composite its LED
    /// segments in Core Animation (0% GPUI/Metal redraw CPU at 30 Hz).
    allow_native: bool,
    using_native: Rc<Cell<bool>>,
    native_host: Option<Entity<NativeLayerHost>>,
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
            bounds: Rc::new(Cell::new(Bounds::default())),
            visible: false,
            allow_native: false,
            using_native: Rc::new(Cell::new(false)),
            native_host: None,
            task: None,
        }
    }

    /// Shows or hides the meter panel; when hidden no background frame timer runs.
    /// `settled` is true once the open/close height & opacity transition has finished.
    pub fn set_visible(&mut self, visible: bool, settled: bool, cx: &mut Context<Self>) {
        self.visible = visible;
        self.allow_native = visible && settled && frame::native_layers::SUPPORTED;
        if !self.allow_native {
            self.using_native.set(false);
        }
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
        self.using_native.set(false);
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
            let channels = self.channels;
            let updated_native = self.using_native.get()
                && self
                    .native_host
                    .as_ref()
                    .is_some_and(|host| host.update(cx, |h, _| h.update_levels(channels)));
            let overlay_suppressed = frame::native_layers::SUPPORTED
                && self.allow_native
                && self
                    .native_host
                    .as_ref()
                    .is_some_and(|host| host.read(cx).overlay_blocked(self.bounds.get()));
            if !updated_native && !overlay_suppressed {
                cx.notify();
            }
        }
        playing || !self.channels.iter().all(Channel::at_rest)
    }
}

fn segment_color(index: usize, count: usize, alpha: f32) -> Hsla {
    let mut color: Hsla = rgb(levels::segment_color(index, count)).into();
    color.a = alpha;
    color
}

fn paint_panel(bounds: Bounds<Pixels>, window: &mut Window) -> Layout {
    let origin = bounds.origin;
    let layout: Layout = levels::layout(f32::from(bounds.size.width));
    window.paint_quad(
        fill(
            Bounds::new(
                point(origin.x + px(layout.panel_x), origin.y),
                size(px(layout.panel_width), px(levels::METER_HEIGHT)),
            ),
            theme::frame(),
        )
        .corner_radii(px(PANEL_RADIUS)),
    );
    layout
}

fn paint_segments(bounds: Bounds<Pixels>, layout: Layout, channels: [Channel; 2], window: &mut Window) {
    let origin = bounds.origin;
    let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let native_host = frame::native_layers::host(window, cx);
        self.native_host = Some(native_host.clone());
        let allow_native = self.allow_native && native_host.read(cx).allowed();
        let using_native = self.using_native.clone();
        let channels = self.channels;
        let bounds_cell = self.bounds.clone();
        let width = f32::from(bounds_cell.get().size.width);
        let layout = levels::layout(width);
        let measured = width > 0.0;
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
                        let prev_width = f32::from(bounds_cell.get().size.width);
                        let painted = f32::from(bounds.size.width);
                        bounds_cell.set(bounds);
                        if (prev_width - painted).abs() > 0.5 {
                            window.refresh();
                        }
                    },
                    move |bounds, _, window, cx| {
                        let layout = paint_panel(bounds, window);
                        let painted_native = allow_native
                            && native_host
                                .update(cx, |host, _| host.sync_levels(bounds, channels, window));
                        using_native.set(painted_native);
                        if !painted_native {
                            paint_segments(bounds, layout, channels, window);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(div().absolute().inset_0().children(labels))
    }
}
