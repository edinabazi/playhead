//! The Sound panel inside the right-hand Sound card (`dock`): Parametric EQ (with draggable curve nodes,
//! AutoEQ `.txt` import, and per-device profiles), BS2B headphone crossfeed, volume boost, and speed.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, App, Bounds, Context, Entity, EventEmitter, FontWeight, IntoElement,
    MouseButton, ParentElement, PathPromptOptions, Pixels, Point, Render, ScrollDelta,
    ScrollEvent, SharedString, Styled, Window,
};
use playhead_core::dsp::FilterType;
use playhead_model::actions::Tone;
use playhead_model::audio::equalizer::{self, PRESETS, STRENGTHS};
use playhead_model::settings::EqualizerSettings;

use super::eq;

pub mod dock;
mod parts;
mod sections;

pub use dock::{DockEvent, SoundDock};
use crate::stores::{LibraryStore, PlaybackStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::chip::Chip;
use crate::widgets::segmented::Segmented;
use crate::widgets::{Button, ButtonVariant, Icon, IconButton, Switch};

const STRENGTH_SEGMENT: f32 = 72.0;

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
            Self::Wide => "WIDE",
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

    /// Fine stepper increment in percent (`0.1%` for ±6/±8, `0.2%` for ±16, `1.0%` for WIDE).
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

pub enum SoundEvent {
    Close,
}

pub struct SoundPanel {
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    /// The equalizer while a curve node is being dragged; committed on mouse release.
    draft: Option<EqualizerSettings>,
    selected_band: usize,
    dragging_band: Option<usize>,
    curve_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// DJ tempo fader state.
    pub(super) tempo_range: TempoRange,
    pub(super) tempo_draft: Option<f64>,
    pub(super) dragging_tempo: bool,
    pub(super) tempo_bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl EventEmitter<SoundEvent> for SoundPanel {}

impl SoundPanel {
    pub fn new(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        cx.observe(&playback, |_, _, cx| cx.notify()).detach();
        let initial_rate = library.read(cx).shell().settings.playback.playback_rate;
        Self {
            library,
            playback,
            draft: None,
            selected_band: 0,
            dragging_band: None,
            curve_bounds: Rc::new(Cell::new(Bounds::default())),
            tempo_range: TempoRange::fit_rate(initial_rate),
            tempo_draft: None,
            dragging_tempo: false,
            tempo_bounds: Rc::new(Cell::new(Bounds::default())),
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

    fn drag_band_to(&mut self, band_idx: usize, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let bounds = self.curve_bounds.get();
        let (freq, gain) = eq::freq_gain_at(bounds, pos);
        let mut equalizer = self.draft.clone().unwrap_or_else(|| self.saved(cx));
        equalizer::edit_parametric_band(&mut equalizer, band_idx, |band| {
            band.frequency = freq;
            if band.filter_type.uses_gain() {
                band.gain_db = gain;
            }
            band.enabled = true;
        });
        equalizer.enabled = true;
        self.playback.update(cx, |playback, cx| {
            playback.preview_equalizer(equalizer.clone(), cx)
        });
        self.draft = Some(equalizer);
        cx.notify();
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        self.dragging_band = None;
        if let Some(equalizer) = self.draft.take() {
            self.commit(equalizer, cx);
        }
        if self.dragging_tempo {
            self.dragging_tempo = false;
            if let Some(rate) = self.tempo_draft.take() {
                self.commit_tempo(rate, cx);
            }
        }
    }

    fn import_autoeq(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import AutoEQ / EqualizerAPO .txt profile".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(selected))) = paths.await else {
                return;
            };
            let Some(path) = selected.into_iter().next() else {
                return;
            };
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "AutoEQ".into());
            let parsed = std::fs::read_to_string(&path)
                .map_err(|e| format!("Could not read file: {e}"))
                .and_then(|raw| equalizer::parse_autoeq_txt(&raw));
            let _ = this.update(cx, |this, cx| match parsed {
                Ok((preamp_db, bands)) => {
                    let count = bands.len();
                    this.selected_band = 0;
                    this.edit(cx, |eq| {
                        equalizer::apply_autoeq_profile(eq, name.clone(), preamp_db, bands);
                    });
                    this.library.update(cx, |lib, cx| {
                        lib.toast(
                            format!("Imported {name} ({count} filters)."),
                            Tone::Success,
                            cx,
                        )
                    });
                }
                Err(error) => {
                    this.library
                        .update(cx, |lib, cx| lib.toast_error(error, cx));
                }
            });
        })
        .detach();
    }

    fn save_for_active_device(&mut self, cx: &mut Context<Self>) {
        let device_key = self.playback.read(cx).active_output_device_key();
        let crossfeed = self
            .library
            .read(cx)
            .shell()
            .settings
            .playback
            .crossfeed_enabled;
        self.edit(cx, |eq| {
            equalizer::save_device_profile(eq, &device_key, crossfeed);
        });
        self.library.update(cx, |lib, cx| {
            lib.toast(
                format!("Saved EQ profile for {device_key}."),
                Tone::Success,
                cx,
            )
        });
    }

    fn stepper(
        id: &'static str,
        label: &'static str,
        value: String,
        on_dec: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        on_inc: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let btn = |suffix: &'static str, glyph: &'static str| {
            div()
                .id(SharedString::from(format!("{id}-{suffix}")))
                .flex()
                .items_center()
                .justify_center()
                .size(px(20.0))
                .rounded(px(theme::RADIUS_XS))
                .bg(theme::wash_tint())
                .hover(|s| s.bg(theme::wash()))
                .cursor_pointer()
                .text_style(TextStyle::Caption)
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::ink())
                .child(glyph)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(theme::SPACE_1))
            .child(
                div()
                    .text_style(TextStyle::Caption)
                    .text_color(theme::muted())
                    .child(label),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::SPACE_2))
                    .child(btn("dec", "−").on_click(cx.listener(move |this, _, _, cx| on_dec(this, cx))))
                    .child(
                        div()
                            .min_w(px(54.0))
                            .text_center()
                            .font_family(theme::mono_family())
                            .text_style(TextStyle::Caption)
                            .text_color(theme::ink())
                            .child(value),
                    )
                    .child(btn("inc", "+").on_click(cx.listener(move |this, _, _, cx| on_inc(this, cx)))),
            )
    }

    fn equalizer_section(
        &self,
        settings: &EqualizerSettings,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let bands = equalizer::effective_bands(settings);
        let selected_idx = self.selected_band.min(bands.len().saturating_sub(1));
        let selected_band = bands.get(selected_idx).copied();

        let mut presets: Vec<_> = PRESETS
            .iter()
            .enumerate()
            .map(|(index, (id, label))| {
                Chip::new(("eq-preset", index), *label, settings.preset == *id).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.selected_band = 0;
                        this.edit(cx, |equalizer| {
                            equalizer::select_preset(equalizer, id);
                            equalizer.enabled = true;
                        })
                    }),
                )
            })
            .collect();
        if let Some(profile) = settings.profile_name.as_deref() {
            presets.push(Chip::new(
                ("eq-preset", PRESETS.len()),
                profile.to_string(),
                settings.preset == "autoeq",
            ));
        }

        let strength = (settings.preset == "quiet").then(|| {
            let selected = STRENGTHS
                .iter()
                .position(|(id, _)| settings.strength == *id)
                .unwrap_or(0);
            let this = cx.entity();
            div()
                .mt(px(theme::SPACE_4))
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

        let bands_for_down = bands.clone();
        let curve = eq::curve(
            settings.clone(),
            bands.clone(),
            selected_idx,
            self.curve_bounds.clone(),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                let bounds = this.curve_bounds.get();
                if let Some(hit) = eq::hit_test_band(bounds, &bands_for_down, event.position) {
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
                }
            }),
        )
        .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
            let delta = match event.delta {
                ScrollDelta::Pixels(p) => f32::from(p.y) as f64 * 0.015,
                ScrollDelta::Lines(l) => l.y as f64 * 0.12,
            };
            if delta.abs() > 1e-4 {
                let idx = this.selected_band;
                this.edit(cx, |eq| {
                    equalizer::edit_parametric_band(eq, idx, |b| {
                        b.q = equalizer::clamp_q(b.q * (1.0 + delta.clamp(-0.3, 0.3)));
                    });
                    eq.enabled = true;
                });
            }
        }));

        // Compact band selector strip + "+ Add" button
        let band_pills: Vec<_> = bands
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let active = i == selected_idx;
                let label = format!("{} · {}", i + 1, equalizer::format_frequency(b.frequency));
                div()
                    .id(("peq-band-pill", i))
                    .px(px(theme::SPACE_3))
                    .py(px(theme::SPACE_1))
                    .rounded(px(theme::RADIUS_FULL))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if active {
                        theme::brand()
                    } else {
                        theme::hairline()
                    })
                    .bg(if active {
                        theme::wash()
                    } else {
                        theme::hover_tint()
                    })
                    .font_family(theme::mono_family())
                    .text_size(px(10.0))
                    .text_color(if !b.enabled {
                        theme::faint()
                    } else if active {
                        theme::ink()
                    } else {
                        theme::muted()
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_band = i;
                        cx.notify();
                    }))
                    .child(label)
            })
            .collect();

        let add_btn = div()
            .id("peq-add-band")
            .px(px(theme::SPACE_3))
            .py(px(theme::SPACE_1))
            .rounded(px(theme::RADIUS_FULL))
            .cursor_pointer()
            .border_1()
            .border_color(theme::hairline())
            .hover(|s| s.bg(theme::wash_tint()))
            .text_size(px(10.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::muted())
            .on_click(cx.listener(|this, _, _, cx| {
                let mut new_idx = 0;
                this.edit(cx, |eq| {
                    new_idx = equalizer::add_parametric_band(eq);
                    eq.enabled = true;
                });
                this.selected_band = new_idx;
            }))
            .child("+ Band");

        // Selected band inspector card
        let band_inspector = selected_band.map(|band| {
            let can_remove = bands.len() > 1;
            let type_chips: Vec<_> = FilterType::ALL
                .into_iter()
                .map(|ft| {
                    let on = band.filter_type == ft;
                    div()
                        .id(SharedString::from(format!("peq-ft-{}", ft.short_label())))
                        .px(px(theme::SPACE_2 + 2.0))
                        .py(px(2.0))
                        .rounded(px(theme::RADIUS_XS))
                        .cursor_pointer()
                        .bg(if on {
                            theme::wash()
                        } else {
                            theme::alpha(theme::ink(), 0.0)
                        })
                        .hover(|s| s.bg(theme::wash_tint()))
                        .font_family(theme::mono_family())
                        .text_size(px(10.0))
                        .font_weight(if on {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if on { theme::ink() } else { theme::muted() })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.edit(cx, |eq| {
                                equalizer::edit_parametric_band(eq, selected_idx, |b| {
                                    b.filter_type = ft;
                                });
                                eq.enabled = true;
                            });
                        }))
                        .child(ft.short_label())
                })
                .collect();

            let freq_step = (band.frequency * 0.08).max(5.0).round();
            let steppers = div()
                .mt(px(theme::SPACE_4))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(theme::SPACE_3))
                .child(Self::stepper(
                    "peq-freq",
                    "Frequency",
                    format!("{} Hz", equalizer::format_frequency(band.frequency)),
                    move |this, cx| {
                        this.edit(cx, |eq| {
                            equalizer::edit_parametric_band(eq, selected_idx, |b| {
                                b.frequency -= freq_step;
                            });
                            eq.enabled = true;
                        });
                    },
                    move |this, cx| {
                        this.edit(cx, |eq| {
                            equalizer::edit_parametric_band(eq, selected_idx, |b| {
                                b.frequency += freq_step;
                            });
                            eq.enabled = true;
                        });
                    },
                    cx,
                ))
                .when(band.filter_type.uses_gain(), |row| {
                    row.child(Self::stepper(
                        "peq-gain",
                        "Gain",
                        eq::format_gain(band.gain_db),
                        move |this, cx| {
                            this.edit(cx, |eq| {
                                equalizer::edit_parametric_band(eq, selected_idx, |b| {
                                    b.gain_db -= 0.5;
                                });
                                eq.enabled = true;
                            });
                        },
                        move |this, cx| {
                            this.edit(cx, |eq| {
                                equalizer::edit_parametric_band(eq, selected_idx, |b| {
                                    b.gain_db += 0.5;
                                });
                                eq.enabled = true;
                            });
                        },
                        cx,
                    ))
                })
                .child(Self::stepper(
                    "peq-q",
                    "Q",
                    format!("{:.2}", band.q),
                    move |this, cx| {
                        this.edit(cx, |eq| {
                            equalizer::edit_parametric_band(eq, selected_idx, |b| {
                                b.q = equalizer::clamp_q(b.q * 0.85);
                            });
                            eq.enabled = true;
                        });
                    },
                    move |this, cx| {
                        this.edit(cx, |eq| {
                            equalizer::edit_parametric_band(eq, selected_idx, |b| {
                                b.q = equalizer::clamp_q(b.q * 1.18);
                            });
                            eq.enabled = true;
                        });
                    },
                    cx,
                ));

            div()
                .mt(px(theme::SPACE_3))
                .rounded(px(theme::RADIUS_MD))
                .bg(theme::hover_tint())
                .px(px(theme::SPACE_4))
                .py(px(theme::SPACE_3))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(theme::SPACE_3))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(theme::SPACE_1))
                                .children(type_chips),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(theme::SPACE_3))
                                .child(
                                    div()
                                        .id("peq-band-toggle")
                                        .cursor_pointer()
                                        .text_style(TextStyle::Caption)
                                        .text_color(if band.enabled {
                                            theme::ink()
                                        } else {
                                            theme::muted()
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.edit(cx, |eq| {
                                                equalizer::edit_parametric_band(
                                                    eq,
                                                    selected_idx,
                                                    |b| b.enabled = !b.enabled,
                                                );
                                            });
                                        }))
                                        .child(if band.enabled { "Active" } else { "Bypassed" }),
                                )
                                .when(can_remove, |bar| {
                                    bar.child(
                                        div()
                                            .id("peq-band-remove")
                                            .cursor_pointer()
                                            .text_style(TextStyle::Caption)
                                            .text_color(theme::danger())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.edit(cx, |eq| {
                                                    equalizer::remove_parametric_band(
                                                        eq,
                                                        selected_idx,
                                                    );
                                                });
                                                this.selected_band =
                                                    selected_idx.saturating_sub(1);
                                            }))
                                            .child("Remove"),
                                    )
                                }),
                        ),
                )
                .child(steppers)
        });

        // Preamp + AutoEQ import + Per-Device profile save row
        let device_key = self.playback.read(cx).active_output_device_key();
        let has_device_profile = settings.device_profiles.contains_key(&device_key);
        let short_device: String = if device_key.chars().count() > 16 {
            format!("{}…", device_key.chars().take(15).collect::<String>())
        } else {
            device_key.clone()
        };
        let device_btn_label = if has_device_profile {
            format!("Update {short_device}")
        } else {
            format!("Save for {short_device}")
        };
        let preamp_row = div()
            .mt(px(theme::SPACE_4))
            .flex()
            .flex_wrap()
            .items_end()
            .justify_between()
            .gap(px(theme::SPACE_3))
            .child(Self::stepper(
                "peq-preamp",
                "Preamp",
                eq::format_gain(settings.preamp_db),
                |this, cx| {
                    this.edit(cx, |eq| {
                        equalizer::set_preamp(eq, eq.preamp_db - 0.5);
                        eq.enabled = true;
                    });
                },
                |this, cx| {
                    this.edit(cx, |eq| {
                        equalizer::set_preamp(eq, eq.preamp_db + 0.5);
                        eq.enabled = true;
                    });
                },
                cx,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::SPACE_2))
                    .child(
                        Button::new("peq-import-autoeq", "Import AutoEQ…")
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|this, _, _, cx| this.import_autoeq(cx))),
                    )
                    .child(
                        Button::new("peq-save-device", device_btn_label)
                            .variant(ButtonVariant::Secondary)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_for_active_device(cx)
                            })),
                    ),
            );

        let enabled = settings.enabled;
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
                            .child(parts::heading("Parametric EQ"))
                            .child(parts::note(
                                "Drag nodes to shape; scroll over the curve to adjust Q",
                            )),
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
                    .mt(px(theme::SPACE_5))
                    .flex()
                    .flex_wrap()
                    .gap(px(theme::SPACE_2))
                    .children(presets),
            )
            .children(strength)
            .child(div().mt(px(theme::SPACE_5)).child(curve))
            .child(
                div()
                    .mt(px(theme::SPACE_3))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(theme::SPACE_2))
                    .children(band_pills)
                    .child(add_btn),
            )
            .children(band_inspector)
            .child(preamp_row)
    }
}

impl Render for SoundPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.draft.clone().unwrap_or_else(|| self.saved(cx));
        div()
            .id("sound-panel")
            .occlude()
            .flex_1()
            .min_h_0()
            .size_full()
            .overflow_y_scroll()
            .p(px(theme::SPACE_6))
        .on_mouse_move(
            cx.listener(|this, event: &gpui_kit::MouseMoveEvent, _, cx| {
                if let Some(band_idx) = this.dragging_band {
                    if event.pressed_button == Some(MouseButton::Left) {
                        this.drag_band_to(band_idx, event.position, cx);
                    } else {
                        this.end_drag(cx);
                    }
                } else if this.dragging_tempo {
                    if event.pressed_button == Some(MouseButton::Left) {
                        this.drag_tempo_to(event.position.x, cx);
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
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .mb(px(theme::SPACE_6))
                .child(
                    div()
                        .text_style(TextStyle::Callout)
                        .text_color(theme::ink())
                        .child("Sound"),
                )
                .child(
                    IconButton::new("sound-close", Icon::X)
                        .size(24.0)
                        .icon_size(14.0)
                        .tooltip("Hide sound")
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(SoundEvent::Close))),
                ),
        )
        .child(self.equalizer_section(&settings, cx))
        .child(self.crossfeed_section(cx))
        .child(self.boost_section(cx))
        .child(self.speed_section(cx))
    }
}
