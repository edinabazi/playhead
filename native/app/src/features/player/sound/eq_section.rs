//! The equalizer section: its title, preset menu and switch, the curve, the bands and the
//! preamp, with a warning and a fix when the curve would clip.

use gpui_kit::{
    div, prelude::*, px, Context, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    ScrollDelta, ScrollEvent, Styled,
};
use playhead_core::dsp::ParametricBand;
use playhead_model::audio::equalizer::{self, STRENGTHS};
use playhead_model::settings::EqualizerSettings;

use super::scrub::Knob;
use super::{parts, SoundPanel};
use crate::features::player::eq::{self, Readout};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};
use crate::widgets::segmented::{self, Segmented};
use crate::widgets::{Button, ButtonVariant, Switch};

/// The width the Strength choice spans, split three ways.
const STRENGTH_WIDTH: f32 = 216.0;
/// Below this the peak is rounding, not clipping.
const CLIP_DB: f64 = 0.3;
/// The controls under an equalizer that is off stay usable, just quieter.
const OFF_OPACITY: f32 = 0.55;
const PREAMP_WIDTH: f32 = 112.0;

impl SoundPanel {
    fn eq_header(&self, settings: &EqualizerSettings, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_4))
            .child(div().flex_1().min_w_0().child(parts::heading("Equalizer")))
            .child(self.preset_menu(settings, cx))
            .child(
                Switch::new("eq-enabled")
                    .checked(settings.enabled)
                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                        let checked = *checked;
                        this.edit(cx, |equalizer| equalizer.enabled = checked)
                    })),
            )
    }

    /// Quiet listening's strength, under the header while that preset is on.
    fn strength(
        &self,
        settings: &EqualizerSettings,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        (settings.preset == "quiet").then(|| {
            let chosen = STRENGTHS
                .iter()
                .position(|(id, _)| settings.strength == *id)
                .unwrap_or(0);
            let panel = cx.entity();
            let segment = (STRENGTH_WIDTH - 2.0 * segmented::INSET) / STRENGTHS.len() as f32;
            div()
                .mt(px(theme::SPACE_5))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(theme::SPACE_5))
                .child(parts::label("Strength"))
                .child(
                    Segmented::new("eq-strength", segment)
                        .options(STRENGTHS.iter().map(|(_, label)| *label))
                        .selected(chosen)
                        .on_change(move |index, _, cx| {
                            let id = STRENGTHS[index].0;
                            panel.update(cx, |this, cx| {
                                this.edit(cx, |equalizer| {
                                    equalizer::select_strength(equalizer, id);
                                    equalizer.enabled = true;
                                })
                            })
                        }),
                )
        })
    }

    /// The curve and what the pointer does on it: drag a node, double-click a node to flatten
    /// it or empty space to add a band there, scroll to widen or narrow the selected band.
    fn eq_curve(
        &self,
        settings: &EqualizerSettings,
        bands: &[ParametricBand],
        selected: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let readout = self
            .dragging_band
            .and_then(|index| bands.get(index).copied())
            .map(|band| Readout { band });
        let hit_bands = bands.to_vec();
        eq::curve(
            settings.clone(),
            bands.to_vec(),
            selected,
            readout,
            self.curve_bounds.clone(),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                let bounds = this.curve_bounds.get();
                let Some(hit) = eq::hit_test_band(bounds, &hit_bands, event.position) else {
                    if event.click_count == 2 {
                        let (frequency, gain) = eq::freq_gain_at(bounds, event.position);
                        this.add_band(Some((frequency, gain)), cx);
                    }
                    return;
                };
                this.selected_band = hit;
                if event.click_count == 2 {
                    this.dragging_band = None;
                    this.edit(cx, |eq| {
                        equalizer::edit_parametric_band(eq, hit, |b| b.gain_db = 0.0);
                    });
                    return;
                }
                this.dragging_band = Some(hit);
                this.drag_band_to(hit, event.position, cx);
            }),
        )
        .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
            let delta = match event.delta {
                ScrollDelta::Pixels(p) => f64::from(f32::from(p.y)) * 0.015,
                ScrollDelta::Lines(l) => f64::from(l.y) * 0.12,
            };
            if delta.abs() > 1e-4 {
                cx.stop_propagation();
                let index = this.selected_band;
                this.edit(cx, |eq| {
                    equalizer::edit_parametric_band(eq, index, |b| {
                        b.q = equalizer::clamp_q(b.q * (1.0 + delta.clamp(-0.3, 0.3)));
                    });
                    eq.enabled = true;
                });
            }
        }))
    }

    /// The preamp, and when the curve peaks over 0 dB, a line saying so with a fix.
    fn preamp(&self, settings: &EqualizerSettings, cx: &mut Context<Self>) -> impl IntoElement {
        let peak = eq::peak_db(settings);
        let clipping = settings.enabled && peak > CLIP_DB;
        div()
            .mt(px(theme::SPACE_5))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::SPACE_5))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(parts::label("Preamp"))
                            .child(parts::note("Headroom for the boosts")),
                    )
                    .child(div().w(px(PREAMP_WIDTH)).flex_none().child(self.field_box(
                        Knob::Preamp,
                        0,
                        Default::default(),
                        true,
                        settings,
                        cx,
                    ))),
            )
            .when(clipping, |preamp| {
                preamp.child(
                    div()
                        .mt(px(theme::SPACE_4))
                        .flex()
                        .items_center()
                        .gap(px(theme::SPACE_3))
                        .px(px(theme::SPACE_4))
                        .py(px(theme::SPACE_3))
                        .rounded(px(theme::RADIUS_SM))
                        .bg(theme::alpha(theme::danger(), 0.1))
                        .child(icon(Icon::TriangleAlert, 14.0, theme::danger()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_style(TextStyle::Caption)
                                .text_color(theme::ink())
                                .child(format!(
                                    "Peaks at {}, which can clip",
                                    eq::format_gain(peak)
                                )),
                        )
                        .child(
                            Button::new("eq-lower-preamp", "Fix")
                                .variant(ButtonVariant::Secondary)
                                .size(crate::widgets::button::ButtonSize::Small)
                                .on_click(cx.listener(|this, _, _, cx| this.lower_preamp(cx))),
                        ),
                )
            })
    }

    pub(super) fn equalizer_section(
        &self,
        settings: &EqualizerSettings,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let bands = equalizer::effective_bands(settings);
        let selected = self.selected_band.min(bands.len().saturating_sub(1));
        let body = div()
            .when(!settings.enabled, |body| body.opacity(OFF_OPACITY))
            .child(
                div()
                    .mt(px(theme::SPACE_5))
                    .child(self.eq_curve(settings, &bands, selected, cx)),
            )
            .child(
                div()
                    .mt(px(theme::SPACE_4))
                    .child(self.band_tabs(&bands, selected, cx)),
            )
            .children(self.band_inspector(settings, &bands, selected, cx))
            .child(self.preamp(settings, cx));
        div()
            .child(self.eq_header(settings, cx))
            .children(self.strength(settings, cx))
            .child(body)
    }
}
