//! The Sound panel inside the right-hand Sound card (`dock`): the equalizer (curve, bands,
//! presets, AutoEQ profiles and per-output curves), crossfeed and volume boost, and tempo.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, App, Bounds, Context, Entity, EventEmitter, IntoElement, MouseButton,
    MouseMoveEvent, ParentElement, Pixels, Point, Render, Styled, Window,
};
use playhead_model::audio::equalizer;
use playhead_model::settings::EqualizerSettings;

use super::eq;

mod actions;
mod bands;
pub mod dock;
mod effects;
mod eq_section;
mod fader;
mod parts;
mod preset_menu;
mod scrub;
mod tempo;

use crate::stores::{LibraryStore, PlaybackStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::{Icon, IconButton};
pub use dock::{DockEvent, SoundDock};
use tempo::TempoRange;

pub enum SoundEvent {
    Close,
}

pub struct SoundPanel {
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    /// The equalizer while a node is dragged or a field scrubbed; committed on release.
    draft: Option<EqualizerSettings>,
    selected_band: usize,
    dragging_band: Option<usize>,
    curve_bounds: Rc<Cell<Bounds<Pixels>>>,
    scrub: Option<scrub::Scrub>,
    tempo_range: TempoRange,
    tempo_draft: Option<f64>,
    dragging_tempo: bool,
    tempo_bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl EventEmitter<SoundEvent> for SoundPanel {}

impl SoundPanel {
    pub fn new(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        let mut last_track: Option<(Option<String>, Option<u64>)> = None;
        cx.observe(&playback, move |_, playback, cx| {
            let pb = playback.read(cx);
            let next = pb
                .track()
                .map(|t| (Some(t.id.clone()), t.bpm.map(f64::to_bits)));
            if next != last_track {
                last_track = next;
                cx.notify();
            }
        })
        .detach();
        let initial_rate = library.read(cx).shell().settings.playback.playback_rate;
        Self {
            library,
            playback,
            draft: None,
            selected_band: 0,
            dragging_band: None,
            curve_bounds: Rc::new(Cell::new(Bounds::default())),
            scrub: None,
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

    /// What the panel shows: the draft while one is being dragged, else what is saved.
    fn settings(&self, cx: &App) -> EqualizerSettings {
        self.draft.clone().unwrap_or_else(|| self.saved(cx))
    }

    fn commit(&mut self, equalizer: EqualizerSettings, cx: &mut Context<Self>) {
        self.draft = None;
        self.playback.update(cx, |playback, cx| {
            playback.edit_settings(cx, |settings| settings.equalizer = equalizer)
        });
    }

    /// Changes the saved equalizer.
    fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut EqualizerSettings)) {
        let mut equalizer = self.saved(cx);
        change(&mut equalizer);
        self.commit(equalizer, cx);
    }

    /// Changes the draft and plays it, to be committed when the pointer lets go.
    fn preview(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut EqualizerSettings)) {
        let mut equalizer = self.settings(cx);
        change(&mut equalizer);
        self.playback.update(cx, |playback, cx| {
            playback.preview_equalizer(equalizer.clone(), cx)
        });
        self.draft = Some(equalizer);
        cx.notify();
    }

    fn drag_band_to(&mut self, index: usize, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let (frequency, gain) = eq::freq_gain_at(self.curve_bounds.get(), pos);
        self.preview(cx, |equalizer| {
            equalizer::edit_parametric_band(equalizer, index, |band| {
                band.frequency = frequency;
                if band.filter_type.uses_gain() {
                    band.gain_db = eq::gain_for_node(band.filter_type, gain);
                }
                band.enabled = true;
            });
            equalizer.enabled = true;
        });
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        let was_dragging = self.dragging_band.take().is_some() || self.scrub.take().is_some();
        if let Some(equalizer) = self.draft.take() {
            self.commit(equalizer, cx);
        } else if was_dragging {
            cx.notify();
        }
        if self.dragging_tempo {
            self.dragging_tempo = false;
            if let Some(rate) = self.tempo_draft.take() {
                self.commit_tempo(rate, cx);
            }
        }
    }

    fn pointer_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let busy = self.dragging_band.is_some() || self.scrub.is_some() || self.dragging_tempo;
        if !busy {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.end_drag(cx);
            return;
        }
        if let Some(index) = self.dragging_band {
            self.drag_band_to(index, event.position, cx);
        } else if self.scrub.is_some() {
            self.scrub_to(f32::from(event.position.x), cx);
        } else {
            self.drag_tempo_to(event.position.x, cx);
        }
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .mb(px(theme::SPACE_7))
            .child(
                div()
                    .text_style(TextStyle::Callout)
                    .text_color(theme::ink())
                    .child("Sound"),
            )
            .child(
                IconButton::new(
                    "sound-close",
                    if cfg!(target_os = "windows") {
                        Icon::ChevronRight
                    } else {
                        Icon::X
                    },
                )
                .size(26.0)
                .icon_size(14.0)
                .tooltip("Hide sound")
                .on_click(cx.listener(|_, _, _, cx| cx.emit(SoundEvent::Close))),
            )
    }
}

impl Render for SoundPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.settings(cx);
        div()
            .id("sound-panel")
            .occlude()
            .flex_1()
            .min_h_0()
            .size_full()
            .overflow_y_scroll()
            .p(px(theme::SPACE_6))
            .on_mouse_move(
                cx.listener(|this, event: &MouseMoveEvent, _, cx| this.pointer_moved(event, cx)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_drag(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_drag(cx)),
            )
            .child(self.header(cx))
            .child(self.equalizer_section(&settings, cx))
            .child(self.effects_section(cx))
            .child(self.tempo_section(cx))
    }
}
