//! How the waveform strip comes and goes (`Player.tsx`, `WaveformEmptyState.tsx`): the
//! placeholder bars fade in and out (one leaves before the next arrives) and pulse while
//! loading, and a freshly decoded waveform takes over in one sweep (`model::motion::sweep`): the
//! bars give way and the waveform grows in under the same soft front.

use gpui_kit::{div, px, App, ElementId, IntoElement, ParentElement, Styled, Window};
use playhead_model::motion::pulse::waveform_pulse;
use playhead_model::motion::sweep;
use playhead_model::motion::Transition;

use crate::theme;
use crate::widgets::motion;

/// The placeholder's bars: 2 px wide, inside the strip's 20 px padding.
const SKELETON_INSET: f32 = 20.0;
const SKELETON_BAR: f32 = 2.0;

/// The placeholder's fade, a bare `{ duration: 0.16 }`.
const FADE: f64 = 0.16;

#[derive(Default)]
struct WaveState {
    /// Track id whose waveform was last shown, so switching straight from one cached track to
    /// another still triggers a sweep even when the cache read beats the next frame.
    shown_track: Option<String>,
    /// When a waveform started sweeping in, and which placeholder it sweeps away.
    sweep: Option<(f64, Option<bool>)>,
    /// The placeholder on screen: whether it is the loading one, and when it starts fading in.
    shown: Option<(bool, f64)>,
    /// The placeholder fading out, and since when.
    leaving: Option<(bool, f64)>,
}

pub struct WaveFrame {
    /// Where the sweep's front is (`sweep::front`); past `1 + SOFT` everything shows.
    pub front: f32,
    /// Placeholders to draw: `(loading, opacity, front)`; a bar the front has passed gives way.
    pub placeholders: Vec<(bool, f32, Option<f32>)>,
    pub now: f64,
}

fn ease_out(t: f64) -> f32 {
    Transition::duration(1.0).progress(t.clamp(0.0, 1.0), 0.0) as f32
}

impl WaveState {
    fn advance(
        &mut self,
        waveform_track: Option<&str>,
        arrived_at: Option<f64>,
        loading: bool,
        now: f64,
        animate: bool,
    ) -> (WaveFrame, bool) {
        let has_waveform = waveform_track.is_some();
        let fade = if animate { FADE } else { 0.0 };
        let arrived = waveform_track.is_some_and(|id| self.shown_track.as_deref() != Some(id));
        if arrived {
            let placeholder = self.shown.take();
            let start = arrived_at.unwrap_or(now).min(now);
            if animate && arrived_at.is_some() && now - start < sweep::LENGTH {
                // Sweep in waveforms that arrived after loading started. If a cache hit beat
                // the loading frame, sweep across the quiet skeleton bars so the right side never
                // flashes empty. Anchoring to `arrived_at` ensures a waveform decoded while the
                // window was minimized or hidden is already settled when the window is restored.
                self.sweep = Some((start, Some(placeholder.is_some_and(|(key, _)| key))));
                self.leaving = None;
            } else {
                self.sweep = None;
                self.leaving = None;
            }
        }
        if !has_waveform {
            self.sweep = None;
            match self.shown {
                Some((key, _)) if key == loading => {}
                Some((key, _)) => {
                    // `mode="wait"`: the old one fades out before the new one fades in.
                    self.leaving = Some((key, now));
                    self.shown = Some((loading, now + fade));
                }
                None => self.shown = Some((loading, now)),
            }
        }
        self.shown_track = waveform_track.map(str::to_string);
        if self.leaving.is_some_and(|(_, at)| now - at >= fade) {
            self.leaving = None;
        }
        if self.sweep.is_some_and(|(at, _)| now - at >= sweep::LENGTH) {
            self.sweep = None;
        }
        let (swept, shown, leaving) = (self.sweep, self.shown, self.leaving);
        let done = 1.0 + sweep::SOFT;
        let front = swept.map_or(done, |(at, _)| sweep::front(now - at));
        let fade_in = |at: f64| {
            if fade == 0.0 {
                1.0
            } else {
                ease_out((now - at) / fade)
            }
        };
        let mut placeholders = Vec::new();
        if let Some((key, at)) = leaving {
            placeholders.push((key, 1.0 - fade_in(at), None));
        }
        if let Some((_, Some(key))) = swept {
            placeholders.push((key, 1.0, Some(front)));
        }
        if let Some((key, at)) = shown.filter(|_| !has_waveform) {
            placeholders.push((key, fade_in(at), None));
        }
        let pulsing = placeholders.iter().any(|(loading, ..)| *loading) && animate;
        let fading = leaving.is_some() || shown.is_some_and(|(_, at)| now - at < fade);
        let needs_frame = front < done || pulsing || fading;
        let frame = WaveFrame {
            front,
            placeholders: if animate {
                placeholders
            } else {
                placeholders
                    .into_iter()
                    .map(|(key, _, front)| (key, 1.0, front))
                    .collect()
            },
            now,
        };
        (frame, needs_frame)
    }
}

pub fn frame(
    waveform_track: Option<&str>,
    arrived_at: Option<f64>,
    loading: bool,
    window: &mut Window,
    cx: &mut App,
) -> WaveFrame {
    let state = window.use_keyed_state(ElementId::Name("waveform-motion".into()), cx, |_, _| {
        WaveState::default()
    });
    let now = motion::now();
    let animate = !motion::reduced(cx);
    let (frame, needs_frame) = state.update(cx, |state, _| {
        state.advance(waveform_track, arrived_at, loading, now, animate)
    });
    if needs_frame {
        window.request_animation_frame();
    }
    frame
}

const SKELETON: [f32; 64] = [
    18., 24., 31., 42., 34., 49., 28., 38., 56., 46., 30., 41., 62., 36., 50., 26., 44., 58., 32.,
    47., 22., 39., 54., 35., 48., 27., 43., 60., 33., 51., 24., 37., 55., 31., 45., 64., 38., 52.,
    29., 41., 57., 34., 49., 25., 40., 53., 30., 46., 59., 35., 50., 28., 42., 56., 32., 47., 23.,
    39., 54., 36., 48., 26., 44., 58.,
];

/// `WaveformEmptyState`: 64 faint bars (`bg-white/25` at 0.24), pulsing while loading. With a
/// sweep `front`, the bars it has passed fade and shrink away.
pub fn placeholder(
    loading: bool,
    opacity: f32,
    front: Option<f32>,
    now: f64,
    pulse: bool,
) -> impl IntoElement {
    let count = SKELETON.len();
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .px(px(SKELETON_INSET))
        .opacity(opacity)
        .child(
            div()
                .flex()
                .w_full()
                .items_center()
                .justify_between()
                .children(SKELETON.iter().enumerate().map(|(index, &height)| {
                    let (scale, alpha) = if loading && pulse {
                        waveform_pulse(now, index, count)
                    } else {
                        (1.0, 0.24)
                    };
                    // Where the bar sits across the strip, inside its 20 px padding.
                    let at = 0.03 + 0.94 * (index as f32 + 0.5) / count as f32;
                    let (gone_alpha, gone_scale) =
                        front.map_or((1.0, 1.0), |front| sweep::bar(sweep::passed(front, at)));
                    div()
                        .w(px(SKELETON_BAR))
                        .h(px((height * 0.58).max(8.0) * scale as f32 * gone_scale))
                        .rounded_full()
                        .bg(theme::alpha(theme::ink(), 0.25 * alpha as f32 * gone_alpha))
                })),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preloaded_waveform_sweeps_once_at_handoff() {
        let mut state = WaveState::default();
        state.advance(Some("a"), Some(1.0), false, 1.0, true);
        let (frame, animating) = state.advance(Some("b"), Some(2.0), false, 2.0, true);
        assert_eq!(frame.front, sweep::front(0.0));
        assert!(animating);

        let (settled, animating) = state.advance(Some("b"), Some(2.0), false, 3.0, true);
        assert_eq!(settled.front, 1.0 + sweep::SOFT);
        assert!(settled.placeholders.is_empty());
        assert!(!animating);
    }

    #[test]
    fn reduced_motion_skips_the_handoff_sweep() {
        let mut state = WaveState::default();
        state.advance(Some("a"), Some(1.0), false, 1.0, false);
        let (frame, animating) = state.advance(Some("b"), Some(2.0), false, 2.0, false);
        assert_eq!(frame.front, 1.0 + sweep::SOFT);
        assert!(!animating);
    }

    #[test]
    fn fresh_waveform_sweeps_in_from_arrival() {
        let mut state = WaveState::default();
        let (frame, needs_frame) = state.advance(Some("a"), Some(10.0), false, 10.01, true);
        let done = 1.0 + sweep::SOFT;
        assert!(frame.front < done);
        assert!(needs_frame);
        assert_eq!(frame.placeholders.len(), 1);
    }

    #[test]
    fn waveform_arrived_while_minimized_skips_stale_sweep() {
        let mut state = WaveState::default();
        // Track A rendered normally and finished sweeping.
        state.advance(Some("a"), Some(1.0), false, 1.0, true);
        let (settled, needs_frame) = state.advance(Some("a"), Some(1.0), false, 2.0, true);
        let done = 1.0 + sweep::SOFT;
        assert_eq!(settled.front, done);
        assert!(!needs_frame);

        // Window is minimized; track B starts and its waveform arrives at t = 10.0.
        // Window is restored at t = 40.0 — waveform should already be rendered.
        let (restored, needs_frame) = state.advance(Some("b"), Some(10.0), false, 40.0, true);
        assert_eq!(restored.front, done);
        assert!(!needs_frame);
        assert!(restored.placeholders.is_empty());
    }

    #[test]
    fn waveform_restored_mid_sweep_resumes_from_elapsed_time() {
        let mut state = WaveState::default();
        state.advance(Some("a"), Some(1.0), false, 2.0, true);

        let mid_time = 10.0 + sweep::LENGTH * 0.5;
        let (frame, needs_frame) = state.advance(Some("b"), Some(10.0), false, mid_time, true);
        let expected = sweep::front(sweep::LENGTH * 0.5);
        assert!((frame.front - expected).abs() < 1e-4);
        assert!(needs_frame);
    }

    #[test]
    fn stale_arrival_clears_previous_loading_placeholder() {
        let mut state = WaveState::default();
        // Window minimized while loading track A.
        state.advance(None, None, true, 1.0, true);
        // Track B waveform arrived at t = 10.0; window restored at t = 40.0.
        let (restored, needs_frame) = state.advance(Some("b"), Some(10.0), false, 40.0, true);
        assert_eq!(restored.front, 1.0 + sweep::SOFT);
        assert!(!needs_frame);
        assert!(restored.placeholders.is_empty());
    }
}
