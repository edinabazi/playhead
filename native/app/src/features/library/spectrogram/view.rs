//! What the Spectrogram window draws: the file's summary, the picture with a frequency axis on
//! the left, time along the bottom and the dB scale on the right, and the lossless verdict.

use std::rc::Rc;

use std::sync::Arc;

use gpui_kit::{
    canvas, div, prelude::*, px, relative, AnyElement, Context, Corners, DismissEvent, IntoElement,
    KeyDownEvent, ParentElement, Render, RenderImage, Styled, Window,
};
use playhead_core::lossless_check::Verdict;
use playhead_core::spectrogram::MIN_DB;

use super::labels::{clock, file_summary, frequency_ticks, khz, time_ticks};
use super::{Picture, SpectrogramDialog, State};
use crate::features::library::file_paths::file_name;
use crate::features::library::lossless;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::modal::{self, CloseHandler, Frame};

const WIDTH: f32 = 980.0;
const PLOT_HEIGHT: f32 = 420.0;
/// The frequency labels' column, left of the plot.
const FREQ_AXIS: f32 = 64.0;
/// The time labels' row, under the plot.
const TIME_AXIS: f32 = 22.0;
const LEGEND_GAP: f32 = 12.0;
const LEGEND_BAR: f32 = 12.0;
const LEGEND_LABELS: f32 = 56.0;
const TICK: f32 = 5.0;
/// Half a caption line, to centre a label on its tick.
const LABEL_HALF: f32 = 7.0;
const DB_STEP: f32 = 20.0;

fn caption(text: impl Into<gpui_kit::SharedString>) -> gpui_kit::Div {
    div()
        .whitespace_nowrap()
        .text_style(TextStyle::Caption)
        .text_color(theme::faint())
        .child(text.into())
}

/// `image` stretched to fill its box exactly. (`img` keeps the image's own aspect ratio, which
/// would push the picture's frequencies off the axis.)
fn stretched(image: &Arc<RenderImage>, radius: f32) -> gpui_kit::Canvas<()> {
    let image = image.clone();
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let corners = Corners::all(px(radius));
            if let Err(error) = window.paint_image(bounds, bounds, corners, image, 0, false) {
                log::debug!("painting the spectrogram failed: {error}");
            }
        },
    )
}

fn cutoff(verdict: Option<Verdict>) -> Option<f64> {
    match verdict? {
        Verdict::Lossy { cutoff_hz } | Verdict::Upsampled { cutoff_hz } => Some(cutoff_hz),
        Verdict::Genuine | Verdict::Unknown => None,
    }
}

/// Frequency labels, right-aligned against their ticks.
fn frequency_axis(nyquist_hz: f64) -> AnyElement {
    let ticks = frequency_ticks(nyquist_hz, 12);
    div()
        .relative()
        .flex_none()
        .w(px(FREQ_AXIS))
        .h(px(PLOT_HEIGHT))
        .children(ticks.into_iter().map(|hz| {
            let y = (1.0 - hz / nyquist_hz) as f32 * PLOT_HEIGHT;
            div()
                .absolute()
                .right_0()
                .top(px(y - LABEL_HALF))
                .flex()
                .items_center()
                .gap(px(theme::SPACE_2))
                .child(caption(khz(hz)))
                .child(div().w(px(TICK)).h(px(1.0)).bg(theme::line_strong()))
        }))
        .into_any_element()
}

/// Time labels, centred under their ticks.
fn time_axis(duration: f64) -> AnyElement {
    let ticks = time_ticks(duration, 10);
    div()
        .relative()
        .flex_1()
        .h(px(TIME_AXIS))
        .children(ticks.into_iter().map(|seconds| {
            div()
                .absolute()
                .top_0()
                .left(relative((seconds / duration.max(1.0)) as f32))
                .w(px(0.0))
                .flex()
                .flex_col()
                .items_center()
                .child(div().w(px(1.0)).h(px(TICK)).bg(theme::line_strong()))
                .child(caption(clock(seconds)))
        }))
        .into_any_element()
}

/// The colour bar and its dB labels.
fn legend(image: &Arc<RenderImage>) -> AnyElement {
    let steps = (-MIN_DB / DB_STEP) as usize;
    div()
        .flex()
        .flex_none()
        .gap(px(theme::SPACE_3))
        .child(
            stretched(image, 3.0)
                .flex_none()
                .w(px(LEGEND_BAR))
                .h(px(PLOT_HEIGHT)),
        )
        .child(
            div()
                .relative()
                .w(px(LEGEND_LABELS))
                .h(px(PLOT_HEIGHT))
                .children((0..=steps).map(|step| {
                    let db = -(step as f32) * DB_STEP;
                    let y = db / MIN_DB * PLOT_HEIGHT;
                    let text = if step == 0 {
                        "0 dB".to_string()
                    } else {
                        format!("\u{2212}{} dB", -db as i32)
                    };
                    div()
                        .absolute()
                        .left_0()
                        .top(px(
                            (y - LABEL_HALF).clamp(-LABEL_HALF, PLOT_HEIGHT - 2.0 * LABEL_HALF)
                        ))
                        .child(caption(text))
                })),
        )
        .into_any_element()
}

/// The picture, or what's happening instead, on black.
fn plot(state: &State, percent: u32, cutoff_hz: Option<f64>) -> AnyElement {
    let message = |text: String| {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_style(TextStyle::Footnote)
            .text_color(theme::muted())
            .child(text)
    };
    let canvas = div()
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(PLOT_HEIGHT))
        .bg(gpui_kit::black())
        .border_1()
        .border_color(theme::hairline())
        .overflow_hidden();
    match state {
        State::Reading => canvas
            .child(message(format!("Reading the file… {percent}%")))
            .into_any_element(),
        State::Failed(error) => canvas
            .child(message(format!("Couldn't draw this file. {error}")))
            .into_any_element(),
        State::Ready(picture) => canvas
            .child(stretched(&picture.image, 0.0).size_full())
            .when_some(cutoff_hz, |canvas, hz| {
                let top = (1.0 - hz / picture.nyquist_hz).clamp(0.0, 1.0) as f32;
                canvas.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(relative(top))
                        .h(px(1.0))
                        .bg(theme::danger().opacity(0.8)),
                )
            })
            .into_any_element(),
    }
}

impl SpectrogramDialog {
    fn description(&self) -> String {
        let artist = self.track.display_artist();
        let name = file_name(&self.track.path);
        if artist.is_empty() {
            name
        } else {
            format!("{artist} · {name}")
        }
    }

    fn summary(&self) -> String {
        match &self.state {
            State::Ready(Picture {
                sample_rate,
                bits,
                channels,
                ..
            }) => file_summary(&self.track, Some(*sample_rate), *bits, Some(*channels)),
            _ => file_summary(&self.track, None, None, None),
        }
    }

    fn chart(&self) -> AnyElement {
        let (nyquist_hz, duration) = match &self.state {
            State::Ready(picture) => (picture.nyquist_hz, picture.duration),
            _ => (
                self.track.sample_rate.unwrap_or(44_100.0) / 2.0,
                self.track.duration,
            ),
        };
        let ready = matches!(self.state, State::Ready(_));
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .child(frequency_axis(nyquist_hz))
                    .child(plot(&self.state, self.percent(), cutoff(self.verdict)))
                    .child(div().w(px(LEGEND_GAP)))
                    .child(legend(&self.legend)),
            )
            .child(
                div()
                    .flex()
                    .child(div().flex_none().w(px(FREQ_AXIS)))
                    .when(ready, |row| row.child(time_axis(duration)))
                    .when(!ready, |row| row.child(div().flex_1().h(px(TIME_AXIS))))
                    .child(
                        div()
                            .flex_none()
                            .w(px(LEGEND_GAP + LEGEND_BAR + theme::SPACE_3 + LEGEND_LABELS)),
                    ),
            )
            .into_any_element()
    }
}

impl Render for SpectrogramDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let close: CloseHandler = Rc::new(move |_, cx| {
            this.update(cx, |_, cx| cx.emit(DismissEvent)).ok();
        });
        let verdict = self.verdict.and_then(lossless::sentence);
        let panel = div()
            .track_focus(&self.focus)
            .key_context("Dialog")
            .capture_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(DismissEvent);
                }
            }))
            .child(modal::header(
                self.track.display_title().to_string(),
                self.description(),
                close.clone(),
            ))
            .child(
                modal::body()
                    .flex()
                    .flex_col()
                    .gap(px(theme::SPACE_5))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(theme::SPACE_5))
                            .child(
                                div()
                                    .text_style(TextStyle::Footnote)
                                    .text_color(theme::muted())
                                    .child(self.summary()),
                            )
                            .when_some(verdict, |row, sentence| {
                                row.child(
                                    div()
                                        .flex_none()
                                        .text_style(TextStyle::Footnote)
                                        .text_color(theme::danger())
                                        .child(sentence),
                                )
                            }),
                    )
                    .child(self.chart()),
            );
        modal::modal(Frame::dialog(WIDTH), panel, close, cx.entity_id(), cx)
    }
}
