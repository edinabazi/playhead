//! The pocket player's progress: a short waveform with the played part in ink and a brand
//! playhead, or a hairline with a dot while the track has no waveform yet. Click or drag seeks.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    canvas, div, fill, point, prelude::*, px, size, App, Bounds, DispatchPhase, Entity,
    IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, RenderOnce,
    Styled, Window,
};
use playhead_model::marker_range::MarkerRange;
use playhead_model::playback_loop::PlaybackLoop;
use playhead_model::waveform::Waveform;

use crate::features::player::waveform::{
    paint_cursor, reconcile_fallback_ticker, ScrubPreview, ScrubThrottle, CURSOR_WIDTH,
};
use crate::features::player::{loop_region, markers::MarkerLayer};
use crate::stores::PlaybackStore;
use crate::theme;
use crate::window::native_layers::{NativeLayerHost, WaveformLayerSpec};

const BAR: f32 = 2.0;
const GAP: f32 = 1.5;
/// The hairline and its dot, without a waveform.
const LINE: f32 = 3.0;
const DOT: f32 = 9.0;

#[derive(IntoElement)]
pub struct Scrubber {
    pub fallback: Rc<Cell<bool>>,
    pub ink: gpui_kit::Hsla,
    pub waveform: Option<Arc<Waveform>>,
    pub markers: Option<Entity<MarkerLayer>>,
    pub marker_range: Option<MarkerRange>,
    pub section: Option<PlaybackLoop>,
    pub progress: f32,
    pub position: f64,
    pub duration: f64,
    pub advancing: f64,
    pub playing: bool,
    pub scrubbing: bool,
    pub height: f32,
    pub enabled: bool,
    pub track_id: Option<String>,
    pub scrub: Entity<Option<ScrubPreview>>,
    pub scrub_throttle: ScrubThrottle,
    pub native_host: Entity<NativeLayerHost>,
    pub playback: Entity<PlaybackStore>,
}

fn paint_bars(
    bounds: Bounds<Pixels>,
    waveform: &Waveform,
    ink: gpui_kit::Hsla,
    progress: f32,
    duration: f64,
    marker_range: Option<MarkerRange>,
    window: &mut Window,
) {
    let width = f32::from(bounds.size.width).max(BAR);
    let height = f32::from(bounds.size.height);
    let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let middle = top + height / 2.0;
    let count = ((width + GAP) / (BAR + GAP)).floor().max(1.0) as usize;
    let played = progress * width;
    for (index, &peak) in waveform.columns_cached(count).iter().enumerate() {
        let offset = index as f32 * (BAR + GAP);
        let half = (peak * (height / 2.0 - 1.0)).max(1.0);
        let mut color = if offset + BAR / 2.0 < played {
            ink
        } else {
            theme::line_strong()
        };
        let time = f64::from((offset + BAR / 2.0) / width) * duration;
        if marker_range.is_some_and(|range| range.is_skipped(time)) {
            color.a *= 0.35;
        }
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
    paint_cursor(bounds, progress, theme::brand(), window);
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

fn fraction(bounds: Bounds<Pixels>, x: Pixels) -> f64 {
    let width = f32::from(bounds.size.width);
    if width <= 0.0 {
        return 0.0;
    }
    (f32::from(x - bounds.origin.x) / width).clamp(0.0, 1.0) as f64
}

impl RenderOnce for Scrubber {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let (paint_at, down_at) = (bounds.clone(), bounds);
        let (progress, enabled) = (self.progress, self.enabled);
        let ink = self.ink;
        let fallback = self.fallback;
        let marker_range = self.marker_range;
        let section = self.section;
        let waveform = self.waveform.filter(|waveform| !waveform.is_empty());
        let (down_scrub, move_scrub, up_scrub) =
            (self.scrub.clone(), self.scrub.clone(), self.scrub);
        let (move_playback, up_playback) = (self.playback.clone(), self.playback);
        let (down_track_id, move_track_id, up_track_id, paint_track_id) = (
            self.track_id.clone(),
            self.track_id.clone(),
            self.track_id.clone(),
            self.track_id,
        );
        let (position, duration, advancing, playing, scrubbing) = (
            self.position,
            self.duration,
            self.advancing,
            self.playing,
            self.scrubbing,
        );
        let (paint_native, down_native, move_native) = (
            self.native_host.clone(),
            self.native_host.clone(),
            self.native_host,
        );
        let (down_throttle, move_throttle) = (self.scrub_throttle.clone(), self.scrub_throttle);
        div()
            .id("pocket-scrubber")
            .relative()
            .w_full()
            .h(px(self.height))
            .child(
                canvas(
                    move |bounds, _, _| paint_at.set(bounds),
                    move |bounds, _, window, cx| {
                        let painted_native = match (&waveform, enabled) {
                            (Some(waveform), true) => paint_native.update(cx, |host, _| {
                                host.sync_waveform(
                                    WaveformLayerSpec {
                                        bounds,
                                        backing_split: None,
                                        scale: window.scale_factor(),
                                        track_id: paint_track_id.as_deref(),
                                        waveform,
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
                                        bar_width: BAR,
                                        bar_gap: GAP,
                                        bar_radius: BAR / 2.0,
                                        cursor_width: CURSOR_WIDTH,
                                        corner_radius: 0.0,
                                    },
                                    window,
                                )
                            }),
                            _ => false,
                        };
                        let occluded = crate::window::native_layers::SUPPORTED
                            && paint_native.read(cx).overlay_blocked(bounds);
                        if reconcile_fallback_ticker(
                            &fallback,
                            painted_native,
                            occluded || waveform.is_none() || !enabled,
                        ) {
                            window.request_animation_frame();
                        }
                        if !painted_native {
                            match (&waveform, enabled) {
                                (Some(waveform), true) => paint_bars(
                                    bounds,
                                    waveform,
                                    ink,
                                    progress,
                                    duration,
                                    marker_range,
                                    window,
                                ),
                                _ => paint_line(bounds, progress, enabled, window),
                            }
                        }
                        if !enabled {
                            return;
                        }
                        let move_scrub = move_scrub.clone();
                        let move_playback = move_playback.clone();
                        let move_track_id = move_track_id.clone();
                        let move_native = move_native.clone();
                        let move_throttle = move_throttle.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase != DispatchPhase::Capture || move_scrub.read(cx).is_none() {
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
                        let up_scrub = up_scrub.clone();
                        let up_playback = up_playback.clone();
                        let up_track_id = up_track_id.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase != DispatchPhase::Capture || event.button != MouseButton::Left
                            {
                                return;
                            }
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
                                    up_playback
                                        .update(cx, |playback, cx| playback.seek_fraction(at, cx));
                                }
                            }
                        });
                    },
                )
                .size_full(),
            )
            .children(section.map(|section| loop_region::band(section, duration)))
            .children(self.markers)
            .when(enabled, |strip| {
                strip
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                        let at = fraction(down_at.get(), event.position.x);
                        let _ = down_native.update(cx, |host, _| host.scrub_waveform(at));
                        down_throttle.note_press(at, duration);
                        down_scrub.update(cx, |s, cx| {
                            *s = Some(ScrubPreview {
                                track_id: down_track_id.clone(),
                                fraction: at,
                            });
                            cx.notify();
                        });
                    })
            })
    }
}
