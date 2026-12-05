//! The foot of every onboarding screen: a track's waveform across the window with one hot cue
//! per step and the playhead parked on the current one. The part already played is lit. The
//! playhead is the one place outside the player where the brand yellow appears.

use gpui_kit::{div, prelude::*, px, FontWeight, IntoElement, ParentElement, SharedString, Styled};

use crate::theme::{self, TextStyle, TypeStyled};

/// The strip's height, under the screen's content.
pub const HEIGHT: f32 = 132.0;
const SIDE: f32 = 48.0;
const BAR: f32 = 2.0;
const PITCH: f32 = 5.0;
const WAVE_TOP: f32 = 34.0;
const WAVE: f32 = 64.0;
const TAB: f32 = 18.0;
const HEAD_DOT: f32 = 8.0;

/// How loud the track is at `t` (0 to 1): a quiet intro, a build, the drop, a breakdown and an
/// outro, so the four cues land on four different parts.
fn envelope(t: f32) -> f32 {
    if t < 0.25 {
        0.28 + t * 1.1
    } else if t < 0.5 {
        0.55 + (t - 0.25) * 1.4
    } else if t < 0.75 {
        0.92 + (t * 40.0).sin() * 0.04
    } else if t < 0.92 {
        0.7
    } else {
        0.7 - (t - 0.92) * 7.0
    }
}

fn bar_height(index: usize, count: usize) -> f32 {
    let i = index as f32;
    let texture = 0.55 + 0.45 * ((i * 1.37).sin() * (i * 0.53 + 1.1).cos()).abs();
    (WAVE * 0.875 * envelope(i / count as f32) * texture).round().max(3.0)
}

/// The strip for step `step` of `labels`, `width` wide (the window's).
pub fn strip(step: usize, labels: &[&'static str], width: f32) -> impl IntoElement {
    let inner = (width - SIDE * 2.0).max(PITCH * 20.0);
    let count = (inner / PITCH) as usize;
    let cue_x = |index: usize| (inner * 0.25 * index as f32).round();
    let head = cue_x(step) + 1.0;

    let bars = (0..count).map(|index| {
        let x = index as f32 * PITCH;
        let height = bar_height(index, count);
        div()
            .absolute()
            .left(px(x))
            .top(px(WAVE / 2.0 - height / 2.0))
            .w(px(BAR))
            .h(px(height))
            .rounded(px(BAR / 2.0))
            .bg(if x < head { theme::ink() } else { theme::line_strong() })
    });

    let cues = labels.iter().enumerate().flat_map(|(index, label)| {
        let (now, done) = (index == step, index < step);
        let tab = div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(TAB))
            .rounded(px(4.0))
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .map(|tab| {
                if now {
                    tab.bg(theme::ink()).text_color(theme::on_ink())
                } else if done {
                    tab.bg(theme::wash()).text_color(theme::ink())
                } else {
                    tab.border_1().border_color(theme::hairline()).text_color(theme::muted())
                }
            })
            .child(SharedString::from((index + 1).to_string()));
        let marker = div()
            .absolute()
            .left(px(cue_x(index)))
            .top_0()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_3))
            .h(px(TAB))
            .child(tab)
            .child(
                div()
                    .text_style(TextStyle::Caption)
                    .whitespace_nowrap()
                    .text_color(if now { theme::ink() } else { theme::muted() })
                    .child(*label),
            );
        let tick = (!now).then(|| {
            div()
                .absolute()
                .left(px(cue_x(index)))
                .top(px(26.0))
                .w(px(1.0))
                .h(px(76.0))
                .bg(theme::hairline())
        });
        tick.into_iter()
            .map(IntoElement::into_any_element)
            .chain([marker.into_any_element()])
    });

    let dot = |top: f32| {
        div()
            .absolute()
            .left(px(head - HEAD_DOT / 2.0))
            .top(px(top))
            .size(px(HEAD_DOT))
            .rounded_full()
            .bg(theme::brand())
    };

    div()
        .absolute()
        .left(px(SIDE))
        .right(px(SIDE))
        .bottom(px(26.0))
        .h(px(106.0))
        .children(cues)
        .child(div().absolute().left_0().right_0().top(px(WAVE_TOP)).h(px(WAVE)).children(bars))
        .child(
            div()
                .absolute()
                .left(px(head - 1.0))
                .top(px(26.0))
                .w(px(2.0))
                .h(px(76.0))
                .bg(theme::brand()),
        )
        .child(dot(22.0))
        .child(dot(98.0))
}
