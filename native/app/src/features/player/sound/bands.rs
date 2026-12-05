//! The equalizer's bands: a row of numbered tabs with + to add one, and the selected band's
//! inspector (its filter, on or bypassed, remove, then frequency, gain and Q).

use gpui_kit::{div, prelude::*, px, Context, FontWeight, IntoElement, ParentElement, Styled};
use playhead_core::dsp::{FilterType, ParametricBand};
use playhead_model::audio::equalizer;
use playhead_model::settings::EqualizerSettings;

use super::scrub::Knob;
use super::SoundPanel;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::select::select;
use crate::widgets::{Icon, IconButton, Switch};

const TAB: f32 = 26.0;

fn filter_name(filter: FilterType) -> &'static str {
    match filter {
        FilterType::Peaking => "Peak",
        FilterType::LowShelf => "Low shelf",
        FilterType::HighShelf => "High shelf",
        FilterType::LowPass => "Low pass",
        FilterType::HighPass => "High pass",
    }
}

impl SoundPanel {
    pub(super) fn add_band(&mut self, frequency_gain: Option<(f64, f64)>, cx: &mut Context<Self>) {
        let mut added = 0;
        self.edit(cx, |eq| {
            added = equalizer::add_parametric_band(eq);
            if let Some((frequency, gain)) = frequency_gain {
                equalizer::edit_parametric_band(eq, added, |band| {
                    band.frequency = frequency;
                    band.gain_db = gain;
                });
            }
            eq.enabled = true;
        });
        self.selected_band = added;
    }

    /// The numbered tabs, one per band, and +.
    pub(super) fn band_tabs(
        &self,
        bands: &[ParametricBand],
        selected: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tabs = bands.iter().enumerate().map(|(index, band)| {
            let chosen = index == selected;
            div()
                .id(("eq-band-tab", index))
                .flex()
                .items_center()
                .justify_center()
                .size(px(TAB))
                .rounded(px(theme::RADIUS_SM))
                .cursor_pointer()
                .font_family(theme::mono_family())
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .bg(if chosen {
                    theme::wash()
                } else {
                    theme::alpha(theme::ink(), 0.0)
                })
                .text_color(match (chosen, band.enabled) {
                    (_, false) => theme::faint(),
                    (true, true) => theme::ink(),
                    (false, true) => theme::muted(),
                })
                .when(!chosen, |tab| {
                    tab.hover(|s| s.bg(theme::wash_tint()).text_color(theme::ink()))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected_band = index;
                    cx.notify();
                }))
                .child((index + 1).to_string())
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(theme::SPACE_1))
            .children(tabs)
            .child(
                IconButton::new("eq-add-band", Icon::Plus)
                    .size(TAB)
                    .icon_size(14.0)
                    .tooltip("Add a band (or double-click the curve)")
                    .on_click(cx.listener(|this, _, _, cx| this.add_band(None, cx))),
            )
    }

    /// The selected band's controls.
    pub(super) fn band_inspector(
        &self,
        settings: &EqualizerSettings,
        bands: &[ParametricBand],
        selected: usize,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let band = *bands.get(selected)?;
        let can_remove = bands.len() > 1;
        let panel = cx.entity();
        let filters: Vec<_> = FilterType::ALL
            .iter()
            .map(|f| filter_name(*f).into())
            .collect();
        let chosen_filter = FilterType::ALL.iter().position(|f| *f == band.filter_type);
        let filter_select = select(
            "eq-band-filter",
            filters,
            chosen_filter,
            "Filter",
            move |index, _, cx| {
                let filter = FilterType::ALL[index];
                panel.update(cx, |this, cx| {
                    this.edit(cx, |eq| {
                        equalizer::edit_parametric_band(eq, selected, |b| b.filter_type = filter);
                        eq.enabled = true;
                    })
                });
            },
        );
        let header = div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_4))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_style(TextStyle::Footnote)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::ink())
                    .child(format!("Band {}", selected + 1)),
            )
            .child(filter_select)
            .child(
                Switch::new("eq-band-on")
                    .checked(band.enabled)
                    .on_change(cx.listener(move |this, on: &bool, _, cx| {
                        let on = *on;
                        this.edit(cx, |eq| {
                            equalizer::edit_parametric_band(eq, selected, |b| b.enabled = on)
                        })
                    })),
            )
            .child(
                IconButton::new("eq-band-remove", Icon::Trash)
                    .size(28.0)
                    .icon_size(15.0)
                    .disabled(!can_remove)
                    .tooltip("Remove band")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit(cx, |eq| equalizer::remove_parametric_band(eq, selected));
                        this.selected_band = selected.saturating_sub(1);
                    })),
            );
        let filter = band.filter_type;
        let fields = div()
            .mt(px(theme::SPACE_5))
            .flex()
            .gap(px(theme::SPACE_3))
            .child(self.field(Knob::Frequency, selected, filter, true, settings, cx))
            .child(self.field(
                Knob::Gain,
                selected,
                filter,
                filter.uses_gain(),
                settings,
                cx,
            ))
            .child(self.field(Knob::Q, selected, filter, true, settings, cx));
        Some(
            div()
                .mt(px(theme::SPACE_4))
                .rounded(px(theme::RADIUS_MD))
                .bg(theme::hover_tint())
                .p(px(theme::SPACE_5))
                .child(header)
                .child(fields),
        )
    }
}
