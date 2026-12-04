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

pub fn frame(
    waveform_track: Option<&str>,
    loading: bool,
    window: &mut Window,
    cx: &mut App,
) -> WaveFrame {
    let has_waveform = waveform_track.is_some();
    let state = window.use_keyed_state(ElementId::Name("waveform-motion".into()), cx, |_, _| {
        WaveState::default()
    });
    let now = motion::now();
    let animate = !motion::reduced(cx);
    let fade = if animate { FADE } else { 0.0 };
    let state = state.update(cx, |state, _| {
        let arrived = waveform_track.is_some_and(|id| state.shown_track.as_deref() != Some(id));
        if arrived {
            let placeholder = state.shown.take();
            if animate {
                // Sweep in every track's waveform (cached or freshly decoded); if a cache hit beat
                // the loading frame, sweep across the quiet skeleton bars so the right side never
                // flashes empty.
                state.sweep = Some((now, Some(placeholder.is_some_and(|(key, _)| key))));
                state.leaving = None;
            } else {
                state.sweep = None;
                state.leaving = placeholder.map(|(key, _)| (key, now));
            }
        }
        if !has_waveform {
            state.sweep = None;
            match state.shown {
                Some((key, _)) if key == loading => {}
                Some((key, _)) => {
                    // `mode="wait"`: the old one fades out before the new one fades in.
                    state.leaving = Some((key, now));
                    state.shown = Some((loading, now + fade));
                }
                None => state.shown = Some((loading, now)),
            }
        }
        state.shown_track = waveform_track.map(str::to_string);
        if state.leaving.is_some_and(|(_, at)| now - at >= fade) {
            state.leaving = None;
        }
        if state.sweep.is_some_and(|(at, _)| now - at >= sweep::LENGTH) {
            state.sweep = None;
        }
        (state.sweep, state.shown, state.leaving)
    });
    let (swept, shown, leaving) = state;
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
    if front < done || pulsing || fading {
        window.request_animation_frame();
    }
    WaveFrame {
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
    }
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
