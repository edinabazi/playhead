//! How the waveform strip comes and goes (`Player.tsx`, `WaveformEmptyState.tsx`): a decoded
//! waveform wipes in from the left, the placeholder bars fade in and out (one leaves before the
//! next arrives), and while loading they pulse.

use gpui_kit::{div, px, App, ElementId, IntoElement, ParentElement, Styled, Window};
use playhead_model::motion::pulse::waveform_pulse;
use playhead_model::motion::{CubicBezier, Transition};

use crate::theme;
use crate::widgets::motion;

/// The placeholder's fade, a bare `{ duration: 0.16 }`.
const FADE: f64 = 0.16;
const WIPE: f64 = 0.55;

#[derive(Default)]
struct WaveState {
    had_waveform: bool,
    /// When a decoded waveform started its wipe.
    reveal: Option<f64>,
    /// The placeholder on screen: whether it is the loading one, and when it starts fading in.
    shown: Option<(bool, f64)>,
    /// The placeholder fading out, and since when.
    leaving: Option<(bool, f64)>,
}

pub struct WaveFrame {
    /// How much of the waveform shows, from the left, and its opacity.
    pub reveal: f32,
    pub opacity: f32,
    /// Placeholders to draw: `(loading, opacity)`.
    pub placeholders: Vec<(bool, f32)>,
    pub now: f64,
}

fn ease_out(t: f64) -> f32 {
    Transition::duration(1.0).progress(t.clamp(0.0, 1.0), 0.0) as f32
}

pub fn frame(
    has_waveform: bool,
    decoded: bool,
    loading: bool,
    window: &mut Window,
    cx: &mut App,
) -> WaveFrame {
    let state = window.use_keyed_state(ElementId::Name("waveform-motion".into()), cx, |_, _| {
        WaveState::default()
    });
    let now = motion::now();
    let fade = if motion::reduced(cx) { 0.0 } else { FADE };
    let animate = !motion::reduced(cx);
    let state = state.update(cx, |state, _| {
        if has_waveform && !state.had_waveform {
            state.reveal = (decoded && animate).then_some(now);
            state.leaving = state.shown.take().map(|(key, _)| (key, now));
        }
        if !has_waveform {
            state.reveal = None;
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
        state.had_waveform = has_waveform;
        if state.leaving.is_some_and(|(_, at)| now - at >= fade) {
            state.leaving = None;
        }
        (state.reveal, state.shown, state.leaving)
    });
    let (reveal, shown, leaving) = state;
    let wipe = Transition::tween(WIPE, CubicBezier(0.22, 1.0, 0.36, 1.0));
    let (reveal, opacity) = match reveal {
        Some(at) if now - at < WIPE => (
            wipe.progress(now - at, 0.0) as f32,
            ease_out((now - at) / 0.08),
        ),
        _ => (1.0, 1.0),
    };
    let fade_in = |at: f64| {
        if fade == 0.0 {
            1.0
        } else {
            ease_out((now - at) / fade)
        }
    };
    let mut placeholders = Vec::new();
    if let Some((key, at)) = leaving {
        placeholders.push((key, 1.0 - fade_in(at)));
    }
    if let Some((key, at)) = shown.filter(|_| !has_waveform) {
        placeholders.push((key, fade_in(at)));
    }
    let pulsing = placeholders.iter().any(|(loading, _)| *loading) && animate;
    let fading = leaving.is_some() || shown.is_some_and(|(_, at)| now - at < fade);
    if reveal < 1.0 || opacity < 1.0 || pulsing || fading {
        window.request_animation_frame();
    }
    WaveFrame {
        reveal,
        opacity,
        placeholders: if animate {
            placeholders
        } else {
            placeholders
                .into_iter()
                .map(|(key, _)| (key, 1.0))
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

/// `WaveformEmptyState`: 64 faint bars (`bg-white/25` at 0.24), pulsing while loading.
pub fn placeholder(loading: bool, opacity: f32, now: f64, pulse: bool) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .px(px(20.0))
        .opacity(opacity)
        .child(
            div()
                .flex()
                .w_full()
                .items_center()
                .justify_between()
                .children(SKELETON.iter().enumerate().map(|(index, &height)| {
                    let (scale, alpha) = if loading && pulse {
                        waveform_pulse(now, index, SKELETON.len())
                    } else {
                        (1.0, 0.24)
                    };
                    div()
                        .w(px(2.0))
                        .h(px((height * 0.58).max(8.0) * scale as f32))
                        .rounded_full()
                        .bg(theme::white(0.25 * alpha as f32))
                })),
        )
}
