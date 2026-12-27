//! The waveform strip (wavesurfer in Electron): one bar per pixel from the cached peaks, played
//! part in the foreground colour, a 2 px primary cursor, click or drag to seek, and markers.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{
    canvas, div, fill, point, prelude::*, px, size, App, Bounds, ContentMask, Corners,
    DispatchPhase, Entity, Hsla, IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, RenderImage, RenderOnce, Styled, Window,
};
use playhead_model::marker_range::MarkerRange;
use playhead_model::motion::sweep;
use playhead_model::waveform::Waveform;

use playhead_model::playback_loop::{LoopDrag, PlaybackLoop};

use super::comments::CommentLayer;
use super::loop_region::{self, DragState};
use super::markers::MarkerLayer;
use super::waveform_motion;
use crate::stores::PlaybackStore;
use crate::theme;
use crate::window::native_layers::{NativeLayerHost, WaveformLayerSpec};

/// The playhead's width.
pub(crate) const CURSOR_WIDTH: f32 = 2.0;
const BAR_WIDTH: f32 = 2.0;
const BAR_GAP: f32 = 1.0;
const BAR_STRIDE: f32 = BAR_WIDTH + BAR_GAP;
const BAR_RADIUS: f32 = 1.0;
/// Dim bars outside the active named-marker playback range so skipped intros/outros read clearly.
const SKIPPED_BAR_ALPHA: f32 = 0.35;

pub const WAVEFORM_HEIGHT: f32 = 60.0;

/// Minimum interval between GPUI elapsed-time text redraws during an active native-layer scrub
/// drag, so the Core Animation playhead tracks the pointer at 120 Hz while GPUI stays cool (#83).
const SCRUB_TEXT_INTERVAL: Duration = Duration::from_millis(125);

/// Pending seek position while the user drags on the waveform; committed on mouse release so
/// playback does not stutter while scrubbing.
#[derive(Clone, Debug, PartialEq)]
pub struct ScrubPreview {
    pub track_id: Option<String>,
    pub fraction: f64,
}

/// Coalesces high-rate mouse-drag events so scrubbing never floods GPUI with redundant full-window
/// redraws (#83).
#[derive(Clone)]
pub struct ScrubThrottle {
    pending: Rc<Cell<bool>>,
    last_second: Rc<Cell<i64>>,
    last_notify: Rc<Cell<Instant>>,
}

impl ScrubThrottle {
    pub fn new(now: Instant) -> Self {
        Self {
            pending: Rc::new(Cell::new(false)),
            last_second: Rc::new(Cell::new(-1)),
            last_notify: Rc::new(Cell::new(now - SCRUB_TEXT_INTERVAL)),
        }
    }

    pub fn clear_pending(&self) {
        self.pending.set(false);
    }

    pub fn note_press(&self, fraction: f64, duration: f64) {
        self.pending.set(true);
        self.last_second.set((fraction * duration).floor() as i64);
        self.last_notify.set(Instant::now());
    }

    /// Returns whether this drag sample should trigger a GPUI `cx.notify()`.
    /// When `native_handled` is true, Core Animation already moved the playhead at 120 Hz, so GPUI
    /// only needs to redraw when the displayed integer second rolls over (throttled to ~15 Hz).
    /// Otherwise (Windows/Linux/overlay fallback), coalesces to at most 1 notify per rendered frame.
    pub fn should_notify(&self, fraction: f64, duration: f64, native_handled: bool) -> bool {
        if self.pending.get() {
            return false;
        }
        if native_handled {
            let sec = (fraction * duration).floor() as i64;
            if sec == self.last_second.get() || self.last_notify.get().elapsed() < SCRUB_TEXT_INTERVAL
            {
                return false;
            }
            self.last_second.set(sec);
            self.last_notify.set(Instant::now());
        }
        self.pending.set(true);
        true
    }
}

#[derive(Clone, PartialEq)]
struct SpriteKey {
    track_id: Option<String>,
    waveform_ptr: usize,
    waveform_len: usize,
    width_bits: u32,
    height_bits: u32,
    scale_bits: u32,
    duration_bits: u64,
    marker_range: Option<MarkerRange>,
    ink: [u8; 4],
    unplayed: [u8; 4],
}

pub struct CachedWaveform {
    key: SpriteKey,
    played: Arc<RenderImage>,
    unplayed: Arc<RenderImage>,
}

/// Shared GPU-backed sprite cache for the static waveform bars so 30 Hz playhead redraws submit
/// 2 clipped images + 1 cursor quad instead of 300–500 individual bar quads into GPUI's R-tree (#82).
pub type WaveformSpriteCache = Rc<RefCell<Option<CachedWaveform>>>;

#[derive(IntoElement)]
pub struct WaveformStrip {
    pub ink: Hsla,
    pub waveform: Option<Arc<Waveform>>,
    /// Motion-clock timestamp when `waveform` became available, so restoring a minimized window
    /// does not replay a stale appear sweep for a track that started earlier.
    pub waveform_arrived_at: Option<f64>,
    pub progress: f32,
    pub position: f64,
    pub advancing: f64,
    pub playing: bool,
    pub scrubbing: bool,
    pub allow_native: bool,
    pub needs_fallback_ticker: Rc<Cell<bool>>,
    pub native_host: Entity<NativeLayerHost>,
    pub markers: Entity<MarkerLayer>,
    pub comments: Entity<CommentLayer>,
    pub duration: f64,
    pub loading: bool,
    /// Track id for the current waveform, so switching tracks always triggers the sweep.
    pub track_id: Option<String>,
    pub has_track: bool,
    pub section: Option<PlaybackLoop>,
    /// The loop's length in bars ("4 bars"), when the track has a BPM.
    pub section_bars: Option<String>,
    /// Active named-marker start/end bounds, if enabled and matched on this track.
    pub marker_range: Option<MarkerRange>,
    pub drag: DragState,
    pub scrub: Entity<Option<ScrubPreview>>,
    pub scrub_throttle: ScrubThrottle,
    pub sprite_cache: WaveformSpriteCache,
    /// Updated on prepaint with the strip's physical pixel width (`logical_width * scale_factor`)
    /// so `WaveformView` can pace playhead redraws to `<= 1` physical pixel per frame (#82).
    pub physical_width: Rc<Cell<f32>>,
    pub playback: Entity<PlaybackStore>,
}

fn hsla_to_bgra(color: Hsla) -> [u8; 4] {
    let rgb = color.to_rgb();
    let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [to_u8(rgb.b), to_u8(rgb.g), to_u8(rgb.r), to_u8(rgb.a)]
}

fn rasterize_waveform(
    waveform: &Waveform,
    size_px: (f32, f32, f32),
    duration: f64,
    marker_range: Option<MarkerRange>,
    colors: ([u8; 4], [u8; 4]),
) -> Option<(Arc<RenderImage>, Arc<RenderImage>)> {
    let (width, height, scale) = size_px;
    let (ink, unplayed) = colors;
    let w_px = (width * scale).round().max(1.0) as u32;
    let h_px = (height * scale).round().max(1.0) as u32;
    if w_px > 8192 || h_px > 1024 {
        return None;
    }
    let byte_len = (w_px as usize).checked_mul(h_px as usize)?.checked_mul(4)?;
    let mut played_buf = vec![0u8; byte_len];
    let mut unplayed_buf = vec![0u8; byte_len];

    let bar_count = ((width + BAR_GAP) / BAR_STRIDE).floor().max(1.0) as usize;
    let columns = waveform.columns_cached(bar_count);
    let mid_y = height * 0.5;
    let max_half = (height * 0.5 - 1.0).max(1.0);
    let radius = BAR_RADIUS * scale;

    for (index, &peak) in columns.iter().enumerate() {
        let offset = index as f32 * BAR_STRIDE;
        let center_x = offset + BAR_WIDTH * 0.5;
        let fraction = (center_x / width).clamp(0.0, 1.0);
        let dimmed = marker_range
            .filter(|_| duration > 0.0)
            .is_some_and(|range| range.is_skipped(f64::from(fraction) * duration));
        let bar_alpha = if dimmed { SKIPPED_BAR_ALPHA } else { 1.0 };
        let half = (peak * max_half).max(1.0);

        let px_x0 = offset * scale;
        let px_x1 = (offset + BAR_WIDTH) * scale;
        let px_y0 = (mid_y - half) * scale;
        let px_y1 = (mid_y + half) * scale;

        let cx = (px_x0 + px_x1) * 0.5;
        let cy = (px_y0 + px_y1) * 0.5;
        let hx = ((px_x1 - px_x0) * 0.5 - radius).max(0.0);
        let hy = ((px_y1 - px_y0) * 0.5 - radius).max(0.0);

        let x_start = (px_x0.floor() as i32).clamp(0, w_px as i32) as u32;
        let x_end = (px_x1.ceil() as i32).clamp(0, w_px as i32) as u32;
        let y_start = (px_y0.floor() as i32).clamp(0, h_px as i32) as u32;
        let y_end = (px_y1.ceil() as i32).clamp(0, h_px as i32) as u32;

        let ink_a = f32::from(ink[3]) * bar_alpha;
        let unplayed_a = f32::from(unplayed[3]) * bar_alpha;

        for py in y_start..y_end {
            let dy = (py as f32 + 0.5 - cy).abs() - hy;
            let row_offset = (py as usize * w_px as usize) * 4;
            for px in x_start..x_end {
                let dx = (px as f32 + 0.5 - cx).abs() - hx;
                let dist = (dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0)) - radius;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let i = row_offset + px as usize * 4;
                played_buf[i] = ink[0];
                played_buf[i + 1] = ink[1];
                played_buf[i + 2] = ink[2];
                played_buf[i + 3] = (ink_a * cov).round() as u8;

                unplayed_buf[i] = unplayed[0];
                unplayed_buf[i + 1] = unplayed[1];
                unplayed_buf[i + 2] = unplayed[2];
                unplayed_buf[i + 3] = (unplayed_a * cov).round() as u8;
            }
        }
    }

    let played = Arc::new(RenderImage::new(vec![image::Frame::new(
        image::RgbaImage::from_raw(w_px, h_px, played_buf)?,
    )]));
    let unplayed = Arc::new(RenderImage::new(vec![image::Frame::new(
        image::RgbaImage::from_raw(w_px, h_px, unplayed_buf)?,
    )]));
    Some((played, unplayed))
}

struct CachedBarsPaint<'a> {
    ink: Hsla,
    bounds: Bounds<Pixels>,
    waveform: &'a Arc<Waveform>,
    track_id: Option<&'a str>,
    progress: f32,
    duration: f64,
    marker_range: Option<MarkerRange>,
    sprite_cache: &'a WaveformSpriteCache,
}

/// Leave the bars in every Metal frame, even when Core Animation moves the cursor.
/// A tooltip or menu can hide the native layer before Metal presents its next frame.
/// Return the boundary between the two sprites so the native sweep only paints changes.
fn paint_cached_bars(params: CachedBarsPaint<'_>, window: &mut Window) -> Option<f32> {
    let CachedBarsPaint {
        ink,
        bounds,
        waveform,
        track_id,
        progress,
        duration,
        marker_range,
        sprite_cache,
    } = params;
    let width = f32::from(bounds.size.width).max(BAR_WIDTH);
    let height = f32::from(bounds.size.height);
    if height <= 0.0 {
        return None;
    }
    let scale = window.scale_factor();
    let ink = hsla_to_bgra(ink);
    let unplayed_color = hsla_to_bgra(theme::line_strong());
    let key = SpriteKey {
        track_id: track_id.map(str::to_string),
        waveform_ptr: Arc::as_ptr(waveform) as usize,
        waveform_len: waveform.peaks.len(),
        width_bits: width.to_bits(),
        height_bits: height.to_bits(),
        scale_bits: scale.to_bits(),
        duration_bits: duration.to_bits(),
        marker_range,
        ink,
        unplayed: unplayed_color,
    };

    let (played, unplayed) = {
        let mut slot = sprite_cache.borrow_mut();
        let needs_rebuild = slot.as_ref().is_none_or(|cached| cached.key != key);
        if needs_rebuild {
            if let Some(old) = slot.take() {
                let _ = window.drop_image(old.played);
                let _ = window.drop_image(old.unplayed);
            }
            let (played, unplayed) = rasterize_waveform(
                waveform,
                (width, height, scale),
                duration,
                marker_range,
                (ink, unplayed_color),
            )?;
            *slot = Some(CachedWaveform {
                key,
                played: played.clone(),
                unplayed: unplayed.clone(),
            });
            (played, unplayed)
        } else {
            let cached = slot.as_ref().expect("checked above");
            (cached.played.clone(), cached.unplayed.clone())
        }
    };

    let played_until = progress * width;
    let played_bars = if played_until <= BAR_WIDTH * 0.5 {
        0
    } else {
        ((played_until - BAR_WIDTH * 0.5) / BAR_STRIDE).ceil() as usize
    };
    let split_x = if played_bars == 0 {
        0.0
    } else {
        (played_bars as f32 * BAR_STRIDE - BAR_GAP * 0.5).clamp(0.0, width)
    };
    let parent_mask = window.content_mask().bounds;
    if split_x > 0.0 {
        let clip = Bounds::new(bounds.origin, size(px(split_x), bounds.size.height))
            .intersect(&parent_mask);
        window
            .with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                window.paint_image(bounds, bounds, Corners::default(), played, 0, false)
            })
            .ok()?;
    }
    if split_x < width {
        let clip = Bounds::new(
            point(bounds.origin.x + px(split_x), bounds.origin.y),
            size(px(width - split_x), bounds.size.height),
        )
        .intersect(&parent_mask);
        window
            .with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                window.paint_image(bounds, bounds, Corners::default(), unplayed, 0, false)
            })
            .ok()?;
    }

    Some(split_x)
}

pub(crate) fn paint_cursor(bounds: Bounds<Pixels>, progress: f32, color: Hsla, window: &mut Window) {
    let width = f32::from(bounds.size.width);
    let cursor = (progress * width).min(width - CURSOR_WIDTH).max(0.0);
    let left = f32::from(bounds.origin.x) + cursor;
    for (x, width, coverage) in soft_columns(left, CURSOR_WIDTH, window.scale_factor()) {
        window.paint_quad(fill(
            Bounds::new(
                point(px(x), bounds.origin.y),
                size(px(width), bounds.size.height),
            ),
            color.opacity(coverage),
        ));
    }
}

/// A `width` wide line at `left` as whole device pixels: its solid middle, and the pixels it only
/// partly covers on either side, each as `(x, width, coverage)`. GPUI rounds a box to whole
/// pixels, so the playhead used to stand still and then jump one, a few times a second (#120).
/// Handing its edges over a little at a time makes it glide instead.
fn soft_columns(left: f32, width: f32, scale: f32) -> impl Iterator<Item = (f32, f32, f32)> {
    let (start, end) = (left * scale, (left + width) * scale);
    let (solid_start, solid_end) = (start.ceil(), end.floor());
    [
        (solid_start - 1.0, 1.0, solid_start - start),
        (solid_start, solid_end - solid_start, 1.0),
        (solid_end, 1.0, end - solid_end),
    ]
    .into_iter()
    .filter(|(_, width, coverage)| *width > 0.0 && *coverage > 1e-3)
    .map(move |(x, width, coverage)| (x / scale, width / scale, coverage))
}

/// `front` is where a new waveform's sweep has reached (`sweep::front`): columns it has passed
/// grow in and fade up under its soft edge, and nothing past it is drawn yet.
#[allow(clippy::too_many_arguments)]
fn paint_bars(
    bounds: Bounds<Pixels>,
    waveform: &Waveform,
    progress: f32,
    front: f32,
    ink: Hsla,
    duration: f64,
    marker_range: Option<MarkerRange>,
    window: &mut Window,
) {
    let width = f32::from(bounds.size.width).max(BAR_WIDTH);
    let height = f32::from(bounds.size.height);
    let middle = f32::from(bounds.origin.y) + height / 2.0;
    let bar_count = ((width + BAR_GAP) / BAR_STRIDE).floor().max(1.0) as usize;
    let played_until = progress * width;
    let columns = waveform.columns_cached(bar_count);
    for (index, &peak) in columns.iter().enumerate() {
        let offset = index as f32 * BAR_STRIDE;
        let center_x = offset + BAR_WIDTH * 0.5;
        let fraction = (center_x / width).clamp(0.0, 1.0);
        let passed = sweep::passed(front, fraction);
        if passed <= 0.0 {
            break;
        }
        let (alpha, share) = sweep::column(passed);
        let dimmed = marker_range
            .filter(|_| duration > 0.0)
            .is_some_and(|range| range.is_skipped(f64::from(fraction) * duration));
        let alpha = if dimmed {
            alpha * SKIPPED_BAR_ALPHA
        } else {
            alpha
        };
        let half = (peak * share * (height / 2.0 - 1.0)).max(1.0);
        let x = f32::from(bounds.origin.x) + offset;
        let color = if center_x < played_until {
            ink
        } else {
            theme::line_strong()
        };
        window.paint_quad(
            fill(
                Bounds::new(
                    point(px(x), px(middle - half)),
                    size(px(BAR_WIDTH), px(half * 2.0)),
                ),
                color.opacity(alpha),
            )
            .corner_radii(px(BAR_RADIUS)),
        );
    }
    let cursor = played_until.min(width - CURSOR_WIDTH).max(0.0);
    let shown = sweep::passed(
        front,
        ((cursor + CURSOR_WIDTH * 0.5) / width).clamp(0.0, 1.0),
    );
    if shown <= 0.0 {
        return;
    }
    paint_cursor(bounds, progress, theme::brand().opacity(shown), window);
}

/// Updates the shared fallback-ticker requirement from the actual painted result and returns
/// `true` only when the requirement changed so `WaveformView::ensure_ticker` reconciles once.
pub(crate) fn reconcile_fallback_ticker(
    slot: &Cell<bool>,
    painted_native: bool,
    suppressed: bool,
) -> bool {
    let next = !painted_native && !suppressed;
    slot.replace(next) != next
}

fn fraction(bounds: Bounds<Pixels>, x: Pixels) -> f64 {
    let width = f32::from(bounds.size.width);
    if width <= 0.0 {
        return 0.0;
    }
    (f32::from(x - bounds.origin.x) / width).clamp(0.0, 1.0) as f64
}

impl RenderOnce for WaveformStrip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let waveform = self.waveform.filter(|waveform| !waveform.is_empty());
        let loading = self.has_track && self.loading;
        let waveform_track = waveform.as_ref().and(self.track_id.as_deref());
        let motion = waveform_motion::frame(
            waveform_track,
            self.waveform_arrived_at,
            loading,
            window,
            cx,
        );
        let pulse = !crate::widgets::motion::reduced(cx);
        let placeholders = motion
            .placeholders
            .iter()
            .map(|&(loading, opacity, front)| {
                waveform_motion::placeholder(loading, opacity, front, motion.now, pulse)
            });
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let paint_bounds = bounds.clone();
        let progress = self.progress;
        let strip = div()
            .relative()
            .h(px(WAVEFORM_HEIGHT))
            .w_full()
            .rounded(px(BAR_RADIUS))
            .overflow_hidden();
        let Some(waveform) = waveform else {
            return strip.children(placeholders).into_any_element();
        };
        let ink = self.ink;
        let front = motion.front;
        let duration = self.duration;
        let section = self.section.filter(|_| duration > 0.0);
        let marker_range = self.marker_range.filter(|r| r.is_active() && duration > 0.0);
        let (down_bounds, move_drag, up_drag) =
            (bounds.clone(), self.drag.clone(), self.drag.clone());
        let down_drag = self.drag.clone();
        let (down_scrub, move_scrub, up_scrub) =
            (self.scrub.clone(), self.scrub.clone(), self.scrub.clone());
        let (move_playback, up_playback) = (self.playback.clone(), self.playback.clone());
        let (down_track_id, move_track_id, up_track_id, paint_track_id) = (
            self.track_id.clone(),
            self.track_id.clone(),
            self.track_id.clone(),
            self.track_id.clone(),
        );
        let sprite_cache = self.sprite_cache;
        let physical_width = self.physical_width;
        let (position, advancing, playing, scrubbing, allow_native) = (
            self.position,
            self.advancing,
            self.playing,
            self.scrubbing,
            self.allow_native,
        );
        let needs_fallback_ticker = self.needs_fallback_ticker;
        let (paint_native, down_native, move_native) = (
            self.native_host.clone(),
            self.native_host.clone(),
            self.native_host,
        );
        let (down_throttle, move_throttle) =
            (self.scrub_throttle.clone(), self.scrub_throttle);
        strip
            .id("waveform")
            .child(
                canvas(
                    move |bounds, window, _| {
                        paint_bounds.set(bounds);
                        physical_width
                            .set(f32::from(bounds.size.width) * window.scale_factor());
                    },
                    move |bounds, _, window, cx| {
                        let settled = front >= 1.0 + sweep::SOFT;
                        let backing_split = if settled {
                            paint_cached_bars(
                                CachedBarsPaint {
                                    ink,
                                    bounds,
                                    waveform: &waveform,
                                    track_id: paint_track_id.as_deref(),
                                    progress,
                                    duration,
                                    marker_range,
                                    sprite_cache: &sprite_cache,
                                },
                                window,
                            )
                        } else {
                            None
                        };
                        let painted_native = backing_split.is_some()
                            && allow_native
                            && paint_native.update(cx, |host, _| {
                                host.sync_waveform(
                                    WaveformLayerSpec {
                                        bounds,
                                        backing_split,
                                        scale: window.scale_factor(),
                                        track_id: paint_track_id.as_deref(),
                                        waveform: &waveform,
                                        duration,
                                        position,
                                        advancing,
                                        playing,
                                        scrubbing,
                                        marker_range,
                                        loop_section: section,
                                        ink,
                                        unplayed: theme::line_strong(),
                                        brand: theme::brand(),
                                        bar_width: BAR_WIDTH,
                                        bar_gap: BAR_GAP,
                                        bar_radius: BAR_RADIUS,
                                        cursor_width: CURSOR_WIDTH,
                                        corner_radius: BAR_RADIUS,
                                    },
                                    window,
                                )
                            });
                        // Masked overlays keep the native sweep. Only actual rendering failure
                        // should start the GPUI ticker, never a drag or an appearance sweep.
                        // `needs_fallback_ticker` is updated only here (never reset during render)
                        // so steady states like an overlapping tooltip never loop animation frames.
                        let suppressed = crate::window::native_layers::SUPPORTED
                            && (!allow_native || !settled);
                        let need_ticker = reconcile_fallback_ticker(
                            &needs_fallback_ticker,
                            painted_native,
                            suppressed,
                        );
                        if need_ticker {
                            window.request_animation_frame();
                        }
                        if backing_split.is_none() {
                            paint_bars(
                                bounds,
                                &waveform,
                                progress,
                                front,
                                ink,
                                duration,
                                marker_range,
                                window,
                            );
                        } else if !painted_native {
                            paint_cursor(bounds, progress, theme::brand(), window);
                        }
                        let move_drag = move_drag.clone();
                        let move_scrub = move_scrub.clone();
                        let move_playback = move_playback.clone();
                        let move_track_id = move_track_id.clone();
                        let move_native = move_native.clone();
                        let move_throttle = move_throttle.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase != DispatchPhase::Capture {
                                return;
                            }
                            if let Some((kind, anchor)) = move_drag.get() {
                                if event.pressed_button != Some(MouseButton::Left) {
                                    move_drag.set(None);
                                    return;
                                }
                                let at = fraction(bounds, event.position.x);
                                move_playback.update(cx, |playback, cx| {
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
                                });
                                return;
                            }
                            if move_scrub.read(cx).is_none() {
                                return;
                            }
                            if event.pressed_button != Some(MouseButton::Left) {
                                let prev = move_scrub.update(cx, |s, cx| {
                                    let prev = s.take();
                                    if prev.is_some() {
                                        cx.notify();
                                    }
                                    prev
                                });
                                if let Some(preview) = prev {
                                    if preview.track_id == move_track_id {
                                        move_playback.update(cx, |playback, cx| {
                                            playback.seek_fraction(preview.fraction, cx)
                                        });
                                    }
                                }
                                return;
                            }
                            let at = fraction(bounds, event.position.x);
                            let native_moved =
                                move_native.update(cx, |host, _| host.scrub_waveform(at));
                            let notify = move_throttle.should_notify(at, duration, native_moved);
                            move_scrub.update(cx, |s, cx| {
                                if let Some(preview) = s.as_mut() {
                                    preview.fraction = at;
                                    if notify {
                                        cx.notify();
                                    }
                                }
                            });
                            cx.stop_propagation();
                        });
                        let up_drag = up_drag.clone();
                        let up_scrub = up_scrub.clone();
                        let up_playback = up_playback.clone();
                        let up_track_id = up_track_id.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase != DispatchPhase::Capture || event.button != MouseButton::Left
                            {
                                return;
                            }
                            up_drag.set(None);
                            let prev = up_scrub.update(cx, |s, cx| {
                                let prev = s.take();
                                if prev.is_some() {
                                    cx.notify();
                                }
                                prev
                            });
                            if let Some(preview) = prev {
                                if preview.track_id == up_track_id {
                                    let at = fraction(bounds, event.position.x);
                                    up_playback.update(cx, |playback, cx| {
                                        playback.seek_fraction(at, cx)
                                    });
                                }
                            }
                        });
                    },
                )
                .size_full(),
            )
            .children(placeholders)
            .children(section.map(|section| {
                let bars = self.section_bars.clone();
                loop_region::overlay(section, bars, duration, &self.drag, &self.playback)
            }))
            .child(self.markers)
            .child(self.comments)
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                let at = fraction(down_bounds.get(), event.position.x);
                // Shift-drag draws a loop; a plain press previews and seeks on release.
                if event.modifiers.shift && duration > 0.0 {
                    down_drag.set(Some((LoopDrag::Create, at * duration)));
                } else {
                    let _ = down_native.update(cx, |host, _| host.scrub_waveform(at));
                    down_throttle.note_press(at, duration);
                    down_scrub.update(cx, |s, cx| {
                        *s = Some(ScrubPreview {
                            track_id: down_track_id.clone(),
                            fraction: at,
                        });
                        cx.notify();
                    });
                }
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::soft_columns;

    #[test]
    fn the_playhead_glides_between_pixels() {
        // On a pixel it is the crisp two-pixel line it always was.
        let still: Vec<_> = soft_columns(10.0, 2.0, 1.0).collect();
        assert_eq!(still, [(10.0, 2.0, 1.0)]);
        // A quarter of the way to the next, a quarter of its light has moved over.
        let moved: Vec<_> = soft_columns(10.25, 2.0, 1.0).collect();
        assert_eq!(moved, [(10.0, 1.0, 0.75), (11.0, 1.0, 1.0), (12.0, 1.0, 0.25)]);
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for step in 0..40 {
                let light: f32 = soft_columns(10.0 + step as f32 * 0.07, 2.0, scale)
                    .map(|(_, width, coverage)| width * coverage)
                    .sum();
                assert!((light - 2.0).abs() < 1e-3);
            }
        }
    }
}
