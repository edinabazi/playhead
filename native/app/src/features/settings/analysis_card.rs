//! The "Analyze missing audio data" card (`AudioAnalysisCard` in `LibrarySettingsPane.tsx`):
//! a button while idle, then the track being analysed and a progress bar.

use gpui_kit::{div, prelude::*, px, relative, AnyElement, Context, IntoElement, Styled};

use super::controls::{card, title_block};
use super::dialog::SettingsDialog;
use crate::stores::analysis::BatchStatus;
use crate::theme;
use crate::widgets::icon::{icon, Icon};

const IDLE_DESCRIPTION: &str = "Generate missing waveforms and BPM estimates. This can take a \
                                while with large libraries or slower computers.";

pub fn analysis_card(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let batch = this.analysis.read(cx).batch().clone();
    let scanning = this.library.read(cx).scanning();
    let busy = batch.busy();
    let description = match batch.status {
        BatchStatus::Preparing => "Preparing audio analysis...".to_string(),
        BatchStatus::Running if !batch.current_title.is_empty() => {
            format!("Analyzing {}", batch.current_title)
        }
        BatchStatus::Running => "Analyzing library audio data.".to_string(),
        _ => IDLE_DESCRIPTION.to_string(),
    };
    // The preparing bar sits at a third, as Electron's pulsing bar does.
    let width = match batch.status {
        BatchStatus::Preparing => 34.0,
        _ => batch.percent(),
    };
    let analysis = this.analysis.clone();
    let enabled = !busy && !scanning;
    card()
        .id("analyze-audio")
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .when(enabled, |card| {
            card.cursor_pointer()
                .hover(|s| s.bg(theme::white(0.065)))
                .on_click(move |_, _, cx| {
                    analysis.update(cx, |analysis, cx| analysis.analyze_missing(cx))
                })
        })
        .when(scanning && !busy, |card| card.opacity(0.5))
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(12.0))
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .size(px(36.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(14.0))
                        .bg(theme::white(0.1))
                        .child(icon(Icon::AudioWaveform, 17.0, theme::text_secondary())),
                )
                .child(title_block("Analyze missing audio data", description).when(
                    busy,
                    |block| {
                        block.child(
                            div()
                                .mt(px(12.0))
                                .h(px(4.0))
                                .w_full()
                                .rounded_full()
                                .overflow_hidden()
                                .bg(theme::white(0.1))
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(width / 100.0))
                                        .rounded_full()
                                        .bg(theme::primary()),
                                ),
                        )
                    },
                )),
        )
        .child(
            div()
                .size(px(32.0))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(icon(
                    if busy {
                        Icon::Loader
                    } else {
                        Icon::ChevronRight
                    },
                    if busy { 16.0 } else { 17.0 },
                    theme::text_secondary(),
                )),
        )
        .into_any_element()
}
