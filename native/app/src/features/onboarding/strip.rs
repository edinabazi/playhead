//! The foot of every onboarding screen: a track's waveform across the window, drawn like the
//! icon's, with one hot cue per step. The yellow playhead glides to the step you're on, the part
//! already played lights up, and the bars around the head move as if the track were playing.

use gpui_kit::{div, prelude::*, px, FontWeight, IntoElement, ParentElement, SharedString, Styled};

use super::motion::Clock;
use crate::theme::{self, TextStyle, TypeStyled};

/// The strip's height, under the screen's content.
pub const HEIGHT: f32 = 136.0;
pub const SIDE: f32 = 48.0;
const BAR: f32 = 3.0;
const PITCH: f32 = 6.0;
const WAVE_TOP: f32 = 34.0;
const WAVE: f32 = 66.0;
const TAB: f32 = 20.0;
const HEAD_DOT: f32 = 10.0;

/// How loud the track is at `t` (0 to 1): a quiet intro, a build, the drop, a breakdown and an
/// outro, so the four cues land on four different parts.
fn envelope(t: f32) -> f32 {
    if t < 0.25 {
        0.26 + t * 1.1
    } else if t < 0.5 {
        0.53 + (t - 0.25) * 1.5
    } else if t < 0.75 {
        0.92 + (t * 40.0).sin() * 0.05
    } else if t < 0.92 {
        0.66
    } else {
        0.66 - (t - 0.92) * 6.5
    }
}

fn bar_height(index: usize, count: usize) -> f32 {
    let i = index as f32;
    let texture = 0.5 + 0.5 * ((i * 1.37).sin() * (i * 0.53 + 1.1).cos()).abs();
    WAVE * 0.9 * envelope(i / count as f32) * texture
}

/// The strip for `labels`, with the playhead at `head` (a step, fractional while it glides) and
/// step `step` current, `width` wide (the window's).
pub fn strip(
    clock: Clock,
    head: f32,
    step: usize,
    labels: &[&'static str],
    width: f32,
) -> impl IntoElement {
    let inner = (width - SIDE * 2.0).max(PITCH * 20.0);
    let count = (inner / PITCH) as usize;
    let cue_x = |index: f32| (inner * 0.25 * index).round();
    let head_x = cue_x(head);

    let bars = (0..count).map(|index| {
        let x = index as f32 * PITCH;
        let near = (-((x - head_x) / 42.0).powi(2)).exp();
        let playing = 1.0 + 0.32 * near * (clock.live * 7.0 + index as f32 * 0.8).sin() * clock.alive();
        let height = (bar_height(index, count) * playing).max(BAR);
        div()
            .absolute()
            .left(px(x))
            .top(px(WAVE / 2.0 - height / 2.0))
            .w(px(BAR))
            .h(px(height))
            .rounded_full()
            .bg(if x < head_x { theme::ink() } else { theme::line_strong() })
    });

    let cues = labels.iter().enumerate().flat_map(|(index, label)| {
        let (now, done) = (index == step, index < step);
        let tab = div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(TAB))
            .rounded(px(6.0))
            .text_size(px(11.5))
            .font_family(theme::mono_family())
            .font_weight(FontWeight::SEMIBOLD)
            .map(|tab| {
                if now {
                    tab.bg(theme::brand()).text_color(theme::on_brand())
                } else if done {
                    tab.bg(theme::wash()).text_color(theme::ink())
                } else {
                    tab.border_1().border_color(theme::hairline()).text_color(theme::muted())
                }
            })
            .child(SharedString::from((index + 1).to_string()));
        // The number sits centred on its cue, so the playhead runs through its middle.
        let marker = div()
            .absolute()
            .left(px(cue_x(index as f32) - TAB / 2.0))
            .top_0()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_4))
            .h(px(TAB))
            .child(tab)
            .child(
                div()
                    .text_style(TextStyle::Caption)
                    .whitespace_nowrap()
                    .text_color(if now { theme::ink() } else { theme::muted() })
                    .when(now, |label| label.font_weight(FontWeight::MEDIUM))
                    .child(*label),
            );
        let tick = div()
            .absolute()
            .left(px(cue_x(index as f32) - 0.5))
            .top(px(28.0))
            .w(px(1.0))
            .h(px(78.0))
            .bg(theme::hairline());
        [tick.into_any_element(), marker.into_any_element()]
    });

    let dot = |top: f32| {
        div()
            .absolute()
            .left(px(head_x - HEAD_DOT / 2.0))
            .top(px(top))
            .size(px(HEAD_DOT))
            .rounded_full()
            .bg(theme::brand())
    };

    div()
        .absolute()
        .left(px(SIDE))
        .right(px(SIDE))
        .bottom(px(24.0))
        .h(px(112.0))
        .children(cues)
        .child(div().absolute().left_0().right_0().top(px(WAVE_TOP)).h(px(WAVE)).children(bars))
        .child(
            div()
                .absolute()
                .left(px(head_x - 1.0))
                .top(px(27.0))
                .w(px(2.0))
                .h(px(80.0))
                .rounded_full()
                .bg(theme::brand()),
        )
        .child(dot(22.0))
        .child(dot(102.0))
}
