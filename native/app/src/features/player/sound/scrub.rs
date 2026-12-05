//! The Sound card's number fields: frequency, gain and Q of the selected band, and the preamp.
//! Drag the value sideways to scrub it, step it with − and +, double-click it to reset it.

use gpui_kit::{
    div, prelude::*, px, ClickEvent, Context, ElementId, FontWeight, MouseButton, MouseDownEvent,
    ParentElement, SharedString, Styled,
};
use playhead_core::dsp::FilterType;
use playhead_model::audio::equalizer;
use playhead_model::settings::EqualizerSettings;

use super::SoundPanel;
use crate::features::player::eq;
use crate::theme::{self, TextStyle, TypeStyled};

const FIELD_HEIGHT: f32 = 28.0;
const STEP_WIDTH: f32 = 20.0;
/// Scrubbing: pixels per octave of frequency, per doubling of Q, and dB per pixel.
const PX_PER_OCTAVE: f32 = 40.0;
const PX_PER_Q_DOUBLING: f32 = 70.0;
const DB_PER_PX: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Knob {
    Frequency,
    Gain,
    Q,
    Preamp,
}

/// A field being scrubbed: which value, of which band, where the pointer went down and the
/// value then.
#[derive(Clone, Copy, Debug)]
pub(super) struct Scrub {
    pub knob: Knob,
    pub band: usize,
    pub start_x: f32,
    pub start: f64,
}

impl Knob {
    fn label(self) -> &'static str {
        match self {
            Self::Frequency => "Frequency",
            Self::Gain => "Gain",
            Self::Q => "Q",
            Self::Preamp => "Preamp",
        }
    }

    pub fn value(self, settings: &EqualizerSettings, band: usize) -> f64 {
        if self == Self::Preamp {
            return settings.preamp_db;
        }
        let bands = equalizer::effective_bands(settings);
        let Some(band) = bands.get(band) else {
            return 0.0;
        };
        match self {
            Self::Frequency => band.frequency,
            Self::Gain => band.gain_db,
            _ => band.q,
        }
    }

    /// Sets the value, rounded to what the field shows, and turns the equalizer on.
    pub fn apply(self, settings: &mut EqualizerSettings, band: usize, value: f64) {
        match self {
            // The preamp alone: the preset and an AutoEQ profile's name stay.
            Self::Preamp => {
                settings.preamp_db = equalizer::clamp_gain(round_to(value, 0.1));
                settings.custom_preamp_db = settings.preamp_db;
            }
            Self::Frequency => equalizer::edit_parametric_band(settings, band, |b| {
                b.frequency = round_frequency(value)
            }),
            Self::Gain => equalizer::edit_parametric_band(settings, band, |b| {
                b.gain_db = round_to(value, 0.1)
            }),
            Self::Q => {
                equalizer::edit_parametric_band(settings, band, |b| b.q = round_to(value, 0.01))
            }
        }
        settings.enabled = true;
    }

    /// The value after the pointer moved `dx` pixels from where the scrub began.
    pub fn scrubbed(self, start: f64, dx: f32) -> f64 {
        match self {
            Self::Frequency => start * 2f64.powf(f64::from(dx / PX_PER_OCTAVE)),
            Self::Q => start * 2f64.powf(f64::from(dx / PX_PER_Q_DOUBLING)),
            Self::Gain | Self::Preamp => start + f64::from(dx) * DB_PER_PX,
        }
    }

    /// One step of − (`-1.0`) or + (`1.0`).
    fn stepped(self, value: f64, direction: f64) -> f64 {
        match self {
            // A sixth of an octave.
            Self::Frequency => value * 2f64.powf(direction / 6.0),
            Self::Q => value * 1.15f64.powf(direction),
            Self::Gain | Self::Preamp => value + 0.5 * direction,
        }
    }

    /// What a double-click puts back; frequency has no neutral value.
    fn reset(self, filter: FilterType) -> Option<f64> {
        match self {
            Self::Gain | Self::Preamp => Some(0.0),
            Self::Q => Some(match filter {
                FilterType::Peaking => 1.41,
                _ => 0.71,
            }),
            Self::Frequency => None,
        }
    }

    fn format(self, value: f64) -> String {
        match self {
            Self::Frequency => eq::format_frequency(value),
            Self::Gain | Self::Preamp => eq::format_gain(value),
            Self::Q => format!("{value:.2}"),
        }
    }
}

fn round_to(value: f64, step: f64) -> f64 {
    (value / step).round() * step
}

/// Three significant figures: `83`, `1240`, `12400`.
fn round_frequency(hz: f64) -> f64 {
    let hz = equalizer::clamp_frequency(hz);
    let magnitude = 10f64.powf(hz.log10().floor() - 2.0).max(1.0);
    round_to(hz, magnitude)
}

/// A − or + inside a field.
fn step(id: ElementId, glyph: &'static str, enabled: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(STEP_WIDTH))
        .h_full()
        .text_style(TextStyle::Body)
        .text_color(theme::muted())
        .when(enabled, |step| {
            step.cursor_pointer()
                .hover(|s| s.text_color(theme::ink()).bg(theme::wash_tint()))
        })
        .child(glyph)
}

impl SoundPanel {
    pub(super) fn start_scrub(&mut self, knob: Knob, band: usize, x: f32, cx: &mut Context<Self>) {
        let start = knob.value(&self.settings(cx), band);
        self.scrub = Some(Scrub {
            knob,
            band,
            start_x: x,
            start,
        });
    }

    pub(super) fn scrub_to(&mut self, x: f32, cx: &mut Context<Self>) {
        let Some(scrub) = self.scrub else { return };
        let value = scrub.knob.scrubbed(scrub.start, x - scrub.start_x);
        self.preview(cx, |settings| scrub.knob.apply(settings, scrub.band, value));
    }

    /// A field for `knob` of `band` with its name above it.
    pub(super) fn field(
        &self,
        knob: Knob,
        band: usize,
        filter: FilterType,
        enabled: bool,
        settings: &EqualizerSettings,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(theme::SPACE_2))
            .child(
                div()
                    .text_style(TextStyle::Caption)
                    .text_color(theme::muted())
                    .child(knob.label()),
            )
            .child(self.field_box(knob, band, filter, enabled, settings, cx))
    }

    /// The field itself; `filter` picks the Q a double-click resets to. A disabled field (the
    /// gain of a pass filter) shows a dash.
    pub(super) fn field_box(
        &self,
        knob: Knob,
        band: usize,
        filter: FilterType,
        enabled: bool,
        settings: &EqualizerSettings,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let value = knob.value(settings, band);
        let scrubbing = self.scrub.is_some_and(|s| s.knob == knob);
        let name = format!("sound-{}", knob.label().to_lowercase());
        let id = |part: &str| ElementId::Name(SharedString::from(format!("{name}-{part}")));
        let step_by = move |this: &mut Self, direction: f64, cx: &mut Context<Self>| {
            this.edit(cx, |settings| {
                let now = knob.value(settings, band);
                knob.apply(settings, band, knob.stepped(now, direction));
            })
        };
        let dec = cx.listener(move |this, _: &ClickEvent, _, cx| step_by(this, -1.0, cx));
        let inc = cx.listener(move |this, _: &ClickEvent, _, cx| step_by(this, 1.0, cx));
        let press = cx.listener(move |this, event: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            if event.click_count == 2 {
                this.scrub = None;
                if let Some(neutral) = knob.reset(filter) {
                    this.edit(cx, |s| knob.apply(s, band, neutral));
                }
                return;
            }
            this.start_scrub(knob, band, f32::from(event.position.x), cx);
            cx.notify();
        });
        let value_text = if enabled {
            knob.format(value)
        } else {
            "—".into()
        };
        div()
            .flex()
            .items_center()
            .h(px(FIELD_HEIGHT))
            .rounded(px(theme::RADIUS_SM))
            .overflow_hidden()
            .bg(theme::wash_tint())
            .border_1()
            .border_color(if scrubbing {
                theme::line_strong()
            } else {
                theme::alpha(theme::ink(), 0.0)
            })
            .when(!enabled, |field| field.opacity(0.5))
            .child(step(id("dec"), "−", enabled).when(enabled, |s| s.on_click(dec)))
            .child(
                div()
                    .id(id("value"))
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .justify_center()
                    .font_family(theme::mono_family())
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::ink())
                    .whitespace_nowrap()
                    .when(enabled, |value| {
                        value
                            .cursor_ew_resize()
                            .on_mouse_down(MouseButton::Left, press)
                    })
                    .child(value_text),
            )
            .child(step(id("inc"), "+", enabled).when(enabled, |s| s.on_click(inc)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrubbing_and_stepping() {
        assert!((Knob::Frequency.scrubbed(100.0, PX_PER_OCTAVE) - 200.0).abs() < 1e-9);
        assert!((Knob::Gain.scrubbed(0.0, 30.0) - 3.0).abs() < 1e-9);
        assert!((Knob::Q.scrubbed(1.0, -PX_PER_Q_DOUBLING) - 0.5).abs() < 1e-9);
        assert_eq!(round_frequency(1243.0), 1240.0);
        assert_eq!(round_frequency(83.4), 83.0);
        assert_eq!(Knob::Gain.reset(FilterType::LowShelf), Some(0.0));
        assert_eq!(Knob::Frequency.reset(FilterType::Peaking), None);
    }
}
