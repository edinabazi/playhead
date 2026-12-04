//! The "Analyse missing audio data" row: an Analyse button while idle, then the track being
//! analysed and a progress bar under the description.

use gpui_kit::{div, prelude::*, px, relative, AnyElement, Context, IntoElement, Styled};

use super::dialog::SettingsDialog;
use super::rows::{row, text};
use crate::stores::analysis::BatchStatus;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::{Button, ButtonVariant};

const IDLE_DESCRIPTION: &str =
    "Generate missing waveforms and BPM estimates. This can take a while.";
const BAR_HEIGHT: f32 = 3.0;

pub fn analysis_row(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> AnyElement {
    let batch = this.analysis.read(cx).batch().clone();
    let scanning = this.library.read(cx).scanning();
    let busy = batch.busy();
    let description = match batch.status {
        BatchStatus::Preparing => "Preparing audio analysis…".to_string(),
        BatchStatus::Running if !batch.current_title.is_empty() => {
            format!("Analysing {}", batch.current_title)
        }
        BatchStatus::Running => "Analysing library audio data.".to_string(),
        _ => IDLE_DESCRIPTION.to_string(),
    };
    // While preparing, the bar sits at a third, as Electron's pulsing bar does.
    let percent = match batch.status {
        BatchStatus::Preparing => 34.0,
        _ => batch.percent(),
    };
    let analysis = this.analysis.clone();
    let control = if busy {
        div()
            .text_style(TextStyle::Caption)
            .text_color(theme::muted())
            .child(format!("{}%", percent.round()))
            .into_any_element()
    } else {
        Button::new("analyse-audio", "Analyse")
            .variant(ButtonVariant::Secondary)
            .disabled(scanning)
            .on_click(move |_, _, cx| {
                analysis.update(cx, |analysis, cx| analysis.analyze_missing(cx))
            })
            .into_any_element()
    };
    let text = text("Analyse missing audio data", description).when(busy, |text| {
        text.child(
            div()
                .mt(px(theme::SPACE_4))
                .h(px(BAR_HEIGHT))
                .w_full()
                .rounded(px(theme::RADIUS_FULL))
                .bg(theme::line_strong())
                .child(
                    div()
                        .h_full()
                        .w(relative(percent / 100.0))
                        .rounded(px(theme::RADIUS_FULL))
                        .bg(theme::ink()),
                ),
        )
    });
    row(text, Some(control)).into_any_element()
}
