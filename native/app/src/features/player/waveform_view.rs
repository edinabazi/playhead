//! Isolated waveform section (`WaveformStrip` + playback error + elapsed/total time row).
//!
//! Owns its own steady playhead timer reading `PlaybackStore::live_position()` so smooth playhead
//! motion stays decoupled from `PlaybackStore`'s 5 Hz status notifications (#80, #81) and never
//! varies based on window focus or `BarsTicker`.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{
    div, prelude::*, px, App, Context, Entity, IntoElement, ParentElement, Render, Styled,
    Subscription, Task, Window,
};
use playhead_model::marker_range::MarkerRange;
use playhead_model::playback_loop::PlaybackLoop;
use playhead_model::{failure, format};

use super::comments::CommentLayer;
use super::error::PlaybackError;
use super::loop_region::DragState;
use super::markers::MarkerLayer;
use super::waveform::{ScrubPreview, ScrubThrottle, WaveformSpriteCache, WaveformStrip};
use crate::stores::{IntegrationsStore, LibraryStore, PlaybackStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::window as frame;

/// Stepped playhead timer cadences (30, 20, or 15 Hz) chosen from the playhead's physical pixel
/// speed so normal 2–5 minute tracks avoid redundant full-window Metal redraws (#81, #82).
const PLAYHEAD_TICK_FAST: Duration = Duration::from_millis(33); // 30 Hz
const PLAYHEAD_TICK_MED: Duration = Duration::from_millis(50); // 20 Hz
const PLAYHEAD_TICK_STEADY: Duration = Duration::from_millis(66); // 15 Hz
/// Stop the background playhead timer after this many consecutive ticks with no `render` call
/// (e.g. minimized window, hidden app, mini-player, or onboarding). The next `render` restarts it.
const MAX_MISSED_RENDERS: u8 = 3;

fn playhead_tick(duration: f64, physical_width: f32) -> Duration {
    if duration <= 0.0 || physical_width <= 0.0 {
        return PLAYHEAD_TICK_STEADY;
    }
    let px_per_sec = f64::from(physical_width) / duration;
    if px_per_sec > 20.0 {
        PLAYHEAD_TICK_FAST
    } else if px_per_sec > 15.0 {
        PLAYHEAD_TICK_MED
    } else {
        PLAYHEAD_TICK_STEADY
    }
}

/// Non-position state of `PlaybackStore` that requires an immediate `WaveformView` redraw even
/// while the steady playhead timer is running.
#[derive(Clone, Debug, PartialEq)]
struct WaveformSnapshot {
    track_id: Option<String>,
    playing: bool,
    loading: bool,
    buffering: bool,
    has_waveform: bool,
    duration_bits: u64,
    error: Option<String>,
    section: Option<PlaybackLoop>,
    section_bars: Option<String>,
    marker_range: Option<MarkerRange>,
}

impl WaveformSnapshot {
    fn of(pb: &PlaybackStore, cx: &App) -> Self {
        let status = pb.status();
        let track = pb.track();
        let duration = if status.duration > 0.0 {
            status.duration
        } else {
            track.map_or(0.0, |t| t.duration)
        };
        let range = pb.active_marker_range(cx);
        Self {
            track_id: track.map(|t| t.id.clone()),
            playing: pb.is_playing(),
            loading: status.loading,
            buffering: status.buffering,
            has_waveform: pb.waveform().is_some(),
            duration_bits: duration.to_bits(),
            error: pb.error().map(str::to_string),
            section: pb.section(),
            section_bars: pb.section_bars(),
            marker_range: range.is_active().then_some(range),
        }
    }
}

pub struct WaveformView {
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    markers: Entity<MarkerLayer>,
    comments: Entity<CommentLayer>,
    loop_drag: DragState,
    scrub: Entity<Option<ScrubPreview>>,
    scrub_throttle: ScrubThrottle,
    sprite_cache: WaveformSpriteCache,
    physical_width: Rc<Cell<f32>>,
    /// True when the GPUI 15-30 Hz playhead fallback timer is needed (non-macOS platforms, or
    /// macOS when native compositing fails unexpectedly outside transient overlays/sweeps).
    /// Written solely in `WaveformStrip`'s paint pass so render/paint never fight over its value.
    needs_fallback_ticker: Rc<Cell<bool>>,
    clock_start: Option<Task<()>>,
    playhead_task: Option<Task<()>>,
    playhead_running: Rc<Cell<bool>>,
    missed_renders: Rc<Cell<u8>>,
    _subscriptions: Vec<Subscription>,
}

impl WaveformView {
    pub fn new(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        integrations: Entity<IntegrationsStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let markers = cx.new(|_| MarkerLayer::new(library.clone(), playback.clone()));
        let comments = cx.new(|cx| {
            CommentLayer::new(
                library.clone(),
                playback.clone(),
                integrations.clone(),
                cx,
            )
        });
        let scrub = cx.new(|_| None);
        let mut last_snapshot = WaveformSnapshot::of(playback.read(cx), cx);
        let mut last_pos = playback.read(cx).live_position();
        let mut last_marker_range = last_snapshot.marker_range;
        let mut last_color = library.read(cx).shell().settings.appearance.waveform_color;
        let subscriptions = vec![
            cx.observe(&scrub, |_, _, cx| cx.notify()),
            cx.observe(&library, move |this, library, cx| {
                let color = library.read(cx).shell().settings.appearance.waveform_color;
                let range = this.playback.read(cx).active_marker_range(cx);
                let next = range.is_active().then_some(range);
                if next != last_marker_range || color != last_color {
                    last_color = color;
                    last_marker_range = next;
                    cx.notify();
                }
            }),
            cx.observe(&playback, move |this, playback, cx| {
                let pb = playback.read(cx);
                let next = WaveformSnapshot::of(pb, cx);
                let pos = pb.live_position();
                let snapshot_changed = next != last_snapshot;
                let jumped = pos < last_pos || (pos - last_pos).abs() > 0.5;
                let second_changed = pos.floor() != last_pos.floor();
                let moved_while_stopped =
                    !this.playhead_running.get() && (pos - last_pos).abs() > 1e-4;
                last_snapshot = next;
                last_pos = pos;
                if snapshot_changed || jumped || second_changed || moved_while_stopped {
                    cx.notify();
                }
            }),
        ];
        Self {
            library,
            playback,
            markers,
            comments,
            loop_drag: DragState::default(),
            scrub,
            scrub_throttle: ScrubThrottle::new(Instant::now()),
            sprite_cache: WaveformSpriteCache::default(),
            physical_width: Rc::new(Cell::new(0.0)),
            needs_fallback_ticker: Rc::new(Cell::new(!frame::native_layers::SUPPORTED)),
            clock_start: None,
            playhead_task: None,
            playhead_running: Rc::new(Cell::new(false)),
            missed_renders: Rc::new(Cell::new(0)),
            _subscriptions: subscriptions,
        }
    }

    fn should_tick(&self, cx: &App) -> bool {
        if !self.needs_fallback_ticker.get() {
            return false;
        }
        let pb = self.playback.read(cx);
        let status = pb.status();
        pb.is_playing()
            && !status.loading
            && !status.buffering
            && pb.error().is_none()
            && pb.waveform().is_some()
    }

    fn tick_interval(&self, cx: &App) -> Duration {
        let pb = self.playback.read(cx);
        let status = pb.status();
        let duration = if status.duration > 0.0 {
            status.duration
        } else {
            pb.track().map_or(0.0, |t| t.duration)
        };
        playhead_tick(duration, self.physical_width.get())
    }

    fn ensure_ticker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.should_tick(cx) {
            self.playhead_task = None;
            self.playhead_running.set(false);
            return;
        }
        if self.playhead_running.get() {
            return;
        }
        self.playhead_running.set(true);
        let running = self.playhead_running.clone();
        let initial_delay = self.tick_interval(cx);
        self.playhead_task = Some(cx.spawn_in(window, async move |this, cx| {
            let mut delay = initial_delay;
            loop {
                cx.background_executor().timer(delay).await;
                let next_delay = this
                    .update(cx, |this, cx| {
                        if !this.should_tick(cx) {
                            return None;
                        }
                        let missed = this.missed_renders.get();
                        if missed >= MAX_MISSED_RENDERS {
                            return None;
                        }
                        this.missed_renders.set(missed.saturating_add(1));
                        cx.notify();
                        Some(this.tick_interval(cx))
                    })
                    .ok()
                    .flatten();
                let Some(next) = next_delay else {
                    break;
                };
                delay = next;
            }
            running.set(false);
        }));
    }
}

impl Render for WaveformView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.missed_renders.set(0);
        self.scrub_throttle.clear_pending();

        let native_host = frame::native_layers::host(window, cx);
        let dragging_loop = self.loop_drag.get().is_some();
        let allow_native = frame::native_layers::SUPPORTED
            && native_host.read(cx).waveform_allowed()
            && !dragging_loop;
        let (live_position, advancing) = self.playback.read(cx).waveform_playback();

        let playback = self.playback.read(cx);
        let status = playback.status().clone();
        let track = playback.track().cloned();
        let playing = playback.is_playing() && !status.loading && !status.buffering;
        let duration = if status.duration > 0.0 {
            status.duration
        } else {
            track.as_ref().map_or(0.0, |track| track.duration)
        };
        let error = playback.error().map(failure::classify);
        let can_use_native = allow_native && error.is_none() && playback.waveform().is_some();

        let track_id = track.as_ref().map(|track| track.id.clone());
        let scrub_fraction = self
            .scrub
            .read(cx)
            .as_ref()
            .filter(|preview| preview.track_id == track_id)
            .map(|preview| preview.fraction);
        let display_position = scrub_fraction.map_or(live_position, |at| at * duration);
        let progress = if let Some(at) = scrub_fraction {
            at.clamp(0.0, 1.0) as f32
        } else if duration > 0.0 {
            (live_position / duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let strip = WaveformStrip {
            ink: theme::palette::waveform_ink(self.library.read(cx).shell().settings.appearance.waveform_color),
            waveform: if error.is_some() {
                None
            } else {
                playback.waveform().cloned()
            },
            waveform_arrived_at: playback.waveform_arrived_at(),
            progress,
            position: display_position,
            advancing,
            playing,
            scrubbing: scrub_fraction.is_some(),
            allow_native: can_use_native,
            needs_fallback_ticker: self.needs_fallback_ticker.clone(),
            native_host,
            markers: self.markers.clone(),
            comments: self.comments.clone(),
            duration,
            loading: error.is_none() && (status.loading || playback.waveform().is_none()),
            track_id,
            has_track: track.is_some(),
            section: playback.section(),
            section_bars: playback.section_bars(),
            marker_range: {
                let range = playback.active_marker_range(cx);
                range.is_active().then_some(range)
            },
            drag: self.loop_drag.clone(),
            scrub: self.scrub.clone(),
            scrub_throttle: self.scrub_throttle.clone(),
            sprite_cache: self.sprite_cache.clone(),
            physical_width: self.physical_width.clone(),
            playback: self.playback.clone(),
        };
        // Without an entrance sweep, the first paint can precede the first audio buffer.
        // Wait briefly for the heard clock, waking the view only once when it starts.
        if !can_use_native || !playing || advancing > 0.0 || scrub_fraction.is_some() {
            self.clock_start = None;
        } else if self.clock_start.is_none() {
            self.clock_start = Some(cx.spawn_in(window, async move |this, cx| {
                for delay in [16, 32, 64, 128, 256] {
                    cx.background_executor()
                        .timer(Duration::from_millis(delay))
                        .await;
                    let waiting = this.update(cx, |this, cx| {
                        let pb = this.playback.read(cx);
                        if !pb.is_playing() || pb.error().is_some() || pb.status().buffering {
                            return false;
                        }
                        if pb.waveform_playback().1 > 0.0 {
                            cx.notify();
                            return false;
                        }
                        true
                    });
                    if !waiting.unwrap_or(false) {
                        break;
                    }
                }
            }));
        }
        self.ensure_ticker(window, cx);
        let retry = self.playback.clone();
        // The waveform is a canvas in Electron, and canvases never drag the window.
        frame::no_drag(div())
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .child(strip)
                    .children(error.map(|failure| PlaybackError {
                        failure,
                        on_retry: Box::new(move |_, _, cx| {
                            retry.update(cx, |playback, cx| playback.retry(cx))
                        }),
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt(px(theme::SPACE_2))
                    .text_style(TextStyle::Caption)
                    .text_color(theme::muted())
                    .child(format::duration(display_position))
                    .child(format::duration(duration)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playhead_tick_picks_cadence_for_physical_speed() {
        // Short 60 s track across a 1900 physical px Retina waveform moves ~32 px/s -> 30 Hz.
        assert_eq!(playhead_tick(60.0, 1900.0), PLAYHEAD_TICK_FAST);
        // Medium 110 s track moves ~17.3 px/s -> 20 Hz (< 1 physical px/frame).
        assert_eq!(playhead_tick(110.0, 1900.0), PLAYHEAD_TICK_MED);
        // Normal 210 s track moves ~9.0 px/s -> 15 Hz (~0.6 physical px/frame).
        assert_eq!(playhead_tick(210.0, 1900.0), PLAYHEAD_TICK_STEADY);
        // Unknown dimensions default safely to steady 15 Hz.
        assert_eq!(playhead_tick(0.0, 1900.0), PLAYHEAD_TICK_STEADY);
        assert_eq!(playhead_tick(180.0, 0.0), PLAYHEAD_TICK_STEADY);
    }

    #[test]
    fn fallback_ticker_reconciliation_never_loops_on_tooltip_overlap_or_recovery() {
        use super::super::waveform::reconcile_fallback_ticker;

        // macOS starts with fallback ticker disabled.
        let slot = Cell::new(false);

        // Native playback, including masked tooltips, needs no GPUI animation frames.
        for _ in 0..5 {
            assert!(!reconcile_fallback_ticker(&slot, true, false));
            assert!(!slot.get());
        }

        // Temporary suppression during a loop drag also needs no ticker.
        for _ in 0..5 {
            assert!(!reconcile_fallback_ticker(&slot, false, true));
            assert!(!slot.get());
        }

        // Unexpected sprite failure while settled and unobstructed: requests 1 frame to start
        // the fallback ticker, then 0 on subsequent frames.
        assert!(reconcile_fallback_ticker(&slot, false, false));
        assert!(slot.get());
        for _ in 0..4 {
            assert!(!reconcile_fallback_ticker(&slot, false, false));
            assert!(slot.get());
        }

        // Native recovery (or overlay suppression): requests 1 frame to stop the ticker, then 0.
        assert!(reconcile_fallback_ticker(&slot, true, false));
        assert!(!slot.get());
        for _ in 0..4 {
            assert!(!reconcile_fallback_ticker(&slot, true, false));
            assert!(!slot.get());
        }
    }
}
