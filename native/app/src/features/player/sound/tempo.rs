//! The tempo section: Master tempo (key lock), a large readout of the change with the BPM it
//! makes and any shift in key, the fader between − and +, and the fader's range.

use gpui_kit::{
    canvas, div, prelude::*, px, Context, ElementId, FontWeight, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, Styled,
};

use super::fader::{
    paint_fader, percent_to_rate, rate_at_x, rate_to_percent, rate_to_semitones, FADER_HEIGHT,
    FADER_INSET_X,
};
use super::{parts, SoundPanel};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::button::ButtonSize;
use crate::widgets::segmented::Segmented;
use crate::widgets::{Button, ButtonVariant, Switch};

const NUDGE: f32 = 28.0;
const READOUT_SIZE: f32 = 26.0;
/// Each of the range choice's four segments.
const RANGE_SEGMENT: f32 = 52.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TempoRange {
    Six,
    Eight,
    Sixteen,
    Wide,
}

impl TempoRange {
    pub const ALL: [Self; 4] = [Self::Six, Self::Eight, Self::Sixteen, Self::Wide];

    pub fn label(self) -> &'static str {
        match self {
            Self::Six => "±6%",
            Self::Eight => "±8%",
            Self::Sixteen => "±16%",
            Self::Wide => "Wide",
        }
    }

    /// Maximum percent deviation (`6.0`, `8.0`, `16.0`, `50.0`).
    pub fn max_percent(self) -> f64 {
        match self {
            Self::Six => 6.0,
            Self::Eight => 8.0,
            Self::Sixteen => 16.0,
            Self::Wide => 50.0,
        }
    }

    /// Fine stepper increment in percent (`0.1%` for ±6/±8, `0.2%` for ±16, `1.0%` for Wide).
    pub fn step_percent(self) -> f64 {
        match self {
            Self::Six | Self::Eight => 0.1,
            Self::Sixteen => 0.2,
            Self::Wide => 1.0,
        }
    }

    /// Picks the tightest DJ range that fits an existing saved playback rate (defaults to ±8%).
    pub fn fit_rate(rate: f64) -> Self {
        let pct = ((rate - 1.0) * 100.0).abs();
        if pct <= 8.05 {
            Self::Eight
        } else if pct <= 16.05 {
            Self::Sixteen
        } else {
            Self::Wide
        }
    }
}

/// `+3.2%`, `−1.0%`, `0.0%`.
fn format_percent(percent: f64) -> String {
    if percent.abs() < 0.05 {
        "0.0%".into()
    } else if percent > 0.0 {
        format!("+{percent:.1}%")
    } else {
        format!("−{:.1}%", percent.abs())
    }
}

fn format_semitones(semitones: f64) -> String {
    let sign = if semitones >= 0.0 { "+" } else { "−" };
    format!("{sign}{:.1} semitones", semitones.abs())
}

/// A − or + beside the fader.
fn nudge(id: &'static str, glyph: &'static str) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(NUDGE))
        .rounded(px(theme::RADIUS_SM))
        .bg(theme::wash_tint())
        .hover(|s| s.bg(theme::wash()).text_color(theme::ink()))
        .cursor_pointer()
        .text_style(TextStyle::Body)
        .text_color(theme::muted())
        .child(glyph)
}

impl SoundPanel {
    pub(super) fn commit_tempo(&mut self, rate: f64, cx: &mut Context<Self>) {
        self.tempo_draft = None;
        self.playback.update(cx, |playback, cx| {
            playback.edit_settings(cx, |settings| settings.playback_rate = rate)
        });
    }

    pub(super) fn drag_tempo_to(&mut self, x: gpui_kit::Pixels, cx: &mut Context<Self>) {
        let rate = rate_at_x(self.tempo_bounds.get(), x, self.tempo_range);
        self.tempo_draft = Some(rate);
        cx.notify();
    }

    fn step_tempo(&mut self, direction: f64, cx: &mut Context<Self>) {
        let range = self.tempo_range;
        let now = rate_to_percent(
            self.library
                .read(cx)
                .shell()
                .settings
                .playback
                .playback_rate,
        );
        self.commit_tempo(
            percent_to_rate(now + direction * range.step_percent(), range),
            cx,
        );
    }

    fn pick_range(&mut self, range: TempoRange, cx: &mut Context<Self>) {
        self.tempo_range = range;
        let now = rate_to_percent(
            self.library
                .read(cx)
                .shell()
                .settings
                .playback
                .playback_rate,
        );
        if now.abs() > range.max_percent() {
            self.commit_tempo(percent_to_rate(now, range), cx);
        } else {
            cx.notify();
        }
    }

    /// The change in large type, then the BPM it makes and the shift in key, and Reset.
    fn tempo_readout(
        &self,
        rate: f64,
        master_tempo: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let percent = rate_to_percent(rate);
        let pitched = percent.abs() >= 0.05;
        let bpm = self
            .playback
            .read(cx)
            .track()
            .and_then(|t| t.bpm.filter(|&b| b > 0.0))
            .map(|bpm| format!("{:.1} BPM", bpm * rate));
        let key = pitched.then(|| {
            if master_tempo {
                "Key unchanged".to_string()
            } else {
                format_semitones(rate_to_semitones(rate))
            }
        });
        div()
            .mt(px(theme::SPACE_5))
            .flex()
            .items_center()
            .gap(px(theme::SPACE_5))
            .child(
                div()
                    .flex_none()
                    .text_size(px(READOUT_SIZE))
                    .line_height(px(READOUT_SIZE + 4.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if pitched {
                        theme::brand()
                    } else {
                        theme::ink()
                    })
                    .child(format_percent(percent)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .children(bpm.map(|bpm| {
                        div()
                            .text_style(TextStyle::Footnote)
                            .text_color(theme::ink())
                            .child(bpm)
                    }))
                    .children(key.map(|key| {
                        div()
                            .text_style(TextStyle::Caption)
                            .text_color(theme::muted())
                            .child(key)
                    })),
            )
            .when(pitched, |row| {
                row.child(
                    Button::new("tempo-reset", "Reset")
                        .variant(ButtonVariant::Secondary)
                        .size(ButtonSize::Small)
                        .on_click(cx.listener(|this, _, _, cx| this.commit_tempo(1.0, cx))),
                )
            })
    }

    /// The fader between − and +, with its scale under it.
    fn tempo_fader(&self, rate: f64, cx: &mut Context<Self>) -> impl IntoElement {
        let range = self.tempo_range;
        let bounds_cell = self.tempo_bounds.clone();
        let fader = div()
            .id("dj-tempo-fader")
            .flex_1()
            .min_w_0()
            .h(px(FADER_HEIGHT))
            .cursor_ew_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    if event.click_count == 2 {
                        this.dragging_tempo = false;
                        this.commit_tempo(1.0, cx);
                        return;
                    }
                    this.dragging_tempo = true;
                    this.drag_tempo_to(event.position.x, cx);
                }),
            )
            .child(
                canvas(
                    move |b, _, _| bounds_cell.set(b),
                    move |b, _, window, _| paint_fader(b, rate, range, window),
                )
                .size_full(),
            );
        let max = range.max_percent() as i32;
        let scale_inset = NUDGE + theme::SPACE_3 + FADER_INSET_X - 6.0;
        div()
            .mt(px(theme::SPACE_4))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::SPACE_3))
                    .child(
                        nudge("tempo-dec", "−")
                            .on_click(cx.listener(|this, _, _, cx| this.step_tempo(-1.0, cx))),
                    )
                    .child(fader)
                    .child(
                        nudge("tempo-inc", "+")
                            .on_click(cx.listener(|this, _, _, cx| this.step_tempo(1.0, cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .px(px(scale_inset))
                    .font_family(theme::mono_family())
                    .text_size(px(9.5))
                    .text_color(theme::faint())
                    .child(format!("−{max}%"))
                    .child("0")
                    .child(format!("+{max}%")),
            )
    }

    /// Tempo: Master tempo, the readout, the fader and its range.
    pub(super) fn tempo_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (saved_rate, master_tempo) = {
            let settings = &self.library.read(cx).shell().settings.playback;
            (settings.playback_rate, settings.preserve_pitch)
        };
        let rate = self.tempo_draft.unwrap_or(saved_rate);
        let panel = cx.entity();
        let chosen = TempoRange::ALL
            .iter()
            .position(|r| *r == self.tempo_range)
            .unwrap_or(1);
        parts::section()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::SPACE_4))
                    .child(div().flex_1().child(parts::heading("Tempo")))
                    .child(
                        div()
                            .text_style(TextStyle::Footnote)
                            .text_color(theme::muted())
                            .child("Master tempo"),
                    )
                    .child(
                        Switch::new(ElementId::Name("keep-pitch".into()))
                            .checked(master_tempo)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                let checked = *checked;
                                this.playback.update(cx, |playback, cx| {
                                    playback.edit_settings(cx, |s| s.preserve_pitch = checked)
                                });
                            })),
                    ),
            )
            .child(self.tempo_readout(rate, master_tempo, cx))
            .child(self.tempo_fader(rate, cx))
            .child(
                div()
                    .mt(px(theme::SPACE_5))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(theme::SPACE_5))
                    .child(parts::label("Range"))
                    .child(
                        Segmented::new("tempo-range", RANGE_SEGMENT)
                            .options(TempoRange::ALL.map(TempoRange::label))
                            .selected(chosen)
                            .on_change(move |index, _, cx| {
                                panel.update(cx, |this, cx| {
                                    this.pick_range(TempoRange::ALL[index], cx)
                                })
                            }),
                    ),
            )
    }
}
