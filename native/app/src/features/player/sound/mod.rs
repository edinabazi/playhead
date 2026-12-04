//! The Sound popover under the player's Sound button (`SoundPanel.tsx`): equalizer on/off,
//! presets, quiet-listening strength, the curve and band sliders, volume boost and speed.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, App, Bounds, Context, Entity, EventEmitter, IntoElement, MouseButton,
    ParentElement, Pixels, Render, Styled, Window,
};
use playhead_model::audio::equalizer::{self, BAND_LABELS, PRESETS, STRENGTHS};
use playhead_model::settings::{EqualizerSettings, EQ_BAND_COUNT};

use super::eq;

mod parts;
mod sections;
use crate::stores::{LibraryStore, PlaybackStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::chip::Chip;
use crate::widgets::segmented::Segmented;
use crate::widgets::{surface, Switch};

const RATES: [f64; 8] = [0.5, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 2.0];
/// 1×, which the speed shows when the saved rate is none of `RATES`.
const NORMAL_RATE: usize = 3;
const PANEL_WIDTH: f32 = 470.0;
/// The panel keeps this much of the window beside it, and no less than `MIN_WIDTH` itself.
const WINDOW_MARGIN: f32 = 340.0;
const MIN_WIDTH: f32 = 320.0;
/// Below the panel, room for the player above it.
const HEIGHT_MARGIN: f32 = 200.0;
const STRENGTH_SEGMENT: f32 = 72.0;
/// Room before the band sliders for the preamp's.
const PREAMP_WIDTH: f32 = 28.0;

#[derive(Clone, Copy, PartialEq)]
enum Slider {
    Preamp,
    Band(usize),
}

pub enum SoundEvent {
    Close,
}

pub struct SoundPanel {
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    /// The equalizer while a slider is dragged; saved on release.
    draft: Option<EqualizerSettings>,
    dragging: Option<Slider>,
    bounds: Vec<Rc<Cell<Bounds<Pixels>>>>,
}

impl EventEmitter<SoundEvent> for SoundPanel {}

impl SoundPanel {
    pub fn new(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        Self {
            library,
            playback,
            draft: None,
            dragging: None,
            bounds: (0..=EQ_BAND_COUNT)
                .map(|_| Rc::new(Cell::new(Bounds::default())))
                .collect(),
        }
    }

    fn saved(&self, cx: &App) -> EqualizerSettings {
        self.library
            .read(cx)
            .shell()
            .settings
            .playback
            .equalizer
            .clone()
    }

    fn commit(&mut self, equalizer: EqualizerSettings, cx: &mut Context<Self>) {
        self.draft = None;
        self.playback.update(cx, |playback, cx| {
            playback.edit_settings(cx, |settings| settings.equalizer = equalizer)
        });
    }

    fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut EqualizerSettings)) {
        let mut equalizer = self.saved(cx);
        change(&mut equalizer);
        self.commit(equalizer, cx);
    }

    fn slider_bounds(&self, slider: Slider) -> Bounds<Pixels> {
        let index = match slider {
            Slider::Preamp => 0,
            Slider::Band(band) => band + 1,
        };
        self.bounds[index].get()
    }

    fn drag_to(&mut self, slider: Slider, y: Pixels, cx: &mut Context<Self>) {
        let gain = eq::gain_at(self.slider_bounds(slider), y);
        let mut equalizer = self.draft.clone().unwrap_or_else(|| self.saved(cx));
        match slider {
            Slider::Preamp => equalizer::set_preamp(&mut equalizer, gain),
            Slider::Band(band) => equalizer::set_band(&mut equalizer, band, gain),
        }
        equalizer.enabled = true;
        self.playback.update(cx, |playback, cx| {
            playback.preview_equalizer(equalizer.clone(), cx)
        });
        self.draft = Some(equalizer);
        cx.notify();
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        self.dragging = None;
        if let Some(equalizer) = self.draft.take() {
            self.commit(equalizer, cx);
        }
    }

    fn slider(
        &self,
        slider: Slider,
        settings: &EqualizerSettings,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (index, label, gain) = match slider {
            Slider::Preamp => (0, "Pre", settings.preamp_db),
            Slider::Band(band) => (
                band + 1,
                BAND_LABELS[band],
                settings.gains_db.get(band).copied().unwrap_or(0.0),
            ),
        };
        eq::band_slider(
            ("eq-band", index),
            label,
            gain,
            !settings.enabled,
            self.bounds[index].clone(),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                if event.click_count == 2 {
                    this.dragging = None;
                    let mut equalizer = this.saved(cx);
                    match slider {
                        Slider::Preamp => equalizer::set_preamp(&mut equalizer, 0.0),
                        Slider::Band(band) => equalizer::set_band(&mut equalizer, band, 0.0),
                    }
                    this.commit(equalizer, cx);
                    return;
                }
                this.dragging = Some(slider);
                this.drag_to(slider, event.position.y, cx);
            }),
        )
    }

    fn equalizer_section(
        &self,
        settings: &EqualizerSettings,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let presets = PRESETS
            .iter()
            .enumerate()
            .map(|(index, (id, label))| {
                Chip::new(("eq-preset", index), *label, settings.preset == *id).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.edit(cx, |equalizer| {
                            equalizer::select_preset(equalizer, id);
                            equalizer.enabled = true;
                        })
                    }),
                )
            })
            .collect::<Vec<_>>();
        let strength = (settings.preset == "quiet").then(|| {
            let selected = STRENGTHS
                .iter()
                .position(|(id, _)| settings.strength == *id)
                .unwrap_or(0);
            let this = cx.entity();
            div()
                .mt(px(theme::SPACE_5))
                .rounded(px(theme::RADIUS_MD))
                .bg(theme::hover_tint())
                .px(px(theme::SPACE_5))
                .py(px(theme::SPACE_4))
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
                                .child("Strength"),
                        )
                        .child(
                            Segmented::new("eq-strength", STRENGTH_SEGMENT)
                                .options(STRENGTHS.iter().map(|(_, label)| *label))
                                .selected(selected)
                                .on_change(move |index, _, cx| {
                                    let id = STRENGTHS[index].0;
                                    this.update(cx, |panel, cx| {
                                        panel.edit(cx, |equalizer| {
                                            equalizer::select_strength(equalizer, id);
                                            equalizer.enabled = true;
                                        })
                                    })
                                }),
                        ),
                )
                .child(parts::note(
                    "Keeps the bass, steps the rest back, for quiet listening",
                ))
        });
        let enabled = settings.enabled;
        let sliders: Vec<_> = (0..EQ_BAND_COUNT)
            .map(|band| {
                self.slider(Slider::Band(band), settings, cx)
                    .into_any_element()
            })
            .collect();
        div()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(theme::SPACE_6))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(parts::heading("Equalizer"))
                            .child(parts::note("Everything Playhead plays")),
                    )
                    .child(
                        Switch::new("eq-enabled")
                            .checked(enabled)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                let checked = *checked;
                                this.edit(cx, |equalizer| equalizer.enabled = checked)
                            })),
                    ),
            )
            .child(
                div()
                    .mt(px(theme::SPACE_6))
                    .flex()
                    .flex_wrap()
                    .gap(px(theme::SPACE_3))
                    .children(presets),
            )
            .children(strength)
            .child(
                div()
                    .mt(px(theme::SPACE_6))
                    .child(eq::curve(settings.clone())),
            )
            .child(
                div()
                    .mt(px(theme::SPACE_3))
                    .flex()
                    .items_start()
                    .gap(px(theme::SPACE_1))
                    .child(
                        div()
                            .mr(px(theme::SPACE_3))
                            .flex()
                            .w(px(PREAMP_WIDTH))
                            .child(self.slider(Slider::Preamp, settings, cx)),
                    )
                    .children(sliders),
            )
    }
}

impl Render for SoundPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.draft.clone().unwrap_or_else(|| self.saved(cx));
        let width = PANEL_WIDTH
            .min(f32::from(window.viewport_size().width) - WINDOW_MARGIN)
            .max(MIN_WIDTH);
        let max_height = f32::from(window.viewport_size().height) - HEIGHT_MARGIN;
        // Inside the ring and the padding.
        let inner = width - 2.0 * (theme::SPACE_7 + 1.0);
        surface::panel(
            div()
                .id("sound-panel")
                .occlude()
                .w(px(width))
                .max_h(px(max_height))
                .overflow_y_scroll(),
        )
        .p(px(theme::SPACE_7))
        .on_mouse_move(
            cx.listener(|this, event: &gpui_kit::MouseMoveEvent, _, cx| {
                if let Some(slider) = this.dragging {
                    if event.pressed_button == Some(MouseButton::Left) {
                        this.drag_to(slider, event.position.y, cx);
                    } else {
                        this.end_drag(cx);
                    }
                }
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| this.end_drag(cx)),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| this.end_drag(cx)),
        )
        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
            if this.dragging.is_none() {
                cx.emit(SoundEvent::Close);
            }
        }))
        .child(self.equalizer_section(&settings, cx))
        .child(self.boost_section(cx))
        .child(self.speed_section(inner, cx))
    }
}
