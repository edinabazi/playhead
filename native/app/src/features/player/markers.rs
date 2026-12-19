//! Markers on the waveform (`WaveformMarkers.tsx`): a faint line with a flag at the top that
//! seeks when clicked, and a bubble on hover to rename, recolour or delete the marker.

use std::collections::HashSet;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    div, prelude::*, px, relative, rgb, Context, Entity, FontWeight, Hsla, IntoElement,
    MouseButton, ParentElement, Render, SharedString, Styled, Subscription, Task, Window,
};
use playhead_model::actions::{delete_marker, marker_slot_map, update_marker};
use playhead_model::records::{MarkerColor, TrackMarker};

use super::marker_bubble::Bubble;
use crate::stores::{LibraryStore, PlaybackStore};
use crate::theme;

/// The 1 px timing line ends at the cue. Keep six whole pixels on either side
/// so layout rounding can't clip the last pixel at the edge of the strip.
const FLAG_RIGHT: f32 = 6.0;
pub(super) const FLAG_LEFT: f32 = FLAG_RIGHT + 1.0;
const FLAG_WIDTH: f32 = FLAG_LEFT + FLAG_RIGHT;
const FLAG_HEIGHT: f32 = 14.0;
const FLAG_RADIUS: f32 = 3.0;
const LINE_OPACITY: f32 = 0.7;

/// High-contrast digit ink over each marker flag color.
fn flag_digit_color(color: Option<MarkerColor>) -> Hsla {
    match color.unwrap_or_default() {
        MarkerColor::Red | MarkerColor::Purple | MarkerColor::Blue => rgb(0xffffff).into(),
        MarkerColor::Yellow
        | MarkerColor::Orange
        | MarkerColor::Pink
        | MarkerColor::Cyan
        | MarkerColor::Green => rgb(0x131313).into(),
    }
}

/// How long the bubble stays after the pointer leaves, so it can travel from flag to bubble.
const HIDE_DELAY: Duration = Duration::from_millis(250);
/// Electron's `maxLength` on the rename field.
const MAX_LABEL: usize = 60;

/// The two places that keep a marker's bubble open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Part {
    Flag,
    Bubble,
}

pub(super) struct Editing {
    pub id: String,
    pub input: Entity<InputState>,
    /// Escape ends editing without saving.
    cancel: bool,
    _events: Subscription,
}

pub struct MarkerLayer {
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    hovered: Option<String>,
    /// The flag and bubble under the pointer: their hover events arrive in either order.
    inside: HashSet<(String, Part)>,
    hide: Option<Task<()>>,
    pub(super) picking: Option<String>,
    pub(super) editing: Option<Editing>,
}

impl MarkerLayer {
    pub fn new(library: Entity<LibraryStore>, playback: Entity<PlaybackStore>) -> Self {
        Self {
            library,
            playback,
            hovered: None,
            inside: HashSet::new(),
            hide: None,
            picking: None,
            editing: None,
        }
    }

    fn track_id(&self, cx: &Context<Self>) -> Option<String> {
        self.playback.read(cx).track().map(|track| track.id.clone())
    }

    pub(super) fn hover(&mut self, id: &str, part: Part, hovered: bool, cx: &mut Context<Self>) {
        let key = (id.to_string(), part);
        if hovered {
            self.inside.insert(key);
            if self.hovered.as_deref() != Some(id) {
                self.hovered = Some(id.to_string());
                cx.notify();
            }
        } else {
            self.inside.remove(&key);
        }
        if !self.inside.is_empty() {
            self.hide = None;
            return;
        }
        self.hide = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HIDE_DELAY).await;
            let _ = this.update(cx, |this, cx| {
                this.hovered = None;
                this.picking = None;
                cx.notify();
            });
        }));
    }

    pub(super) fn seek(&mut self, time: f64, cx: &mut Context<Self>) {
        self.playback
            .update(cx, |playback, cx| playback.seek_to(time, cx));
    }

    pub(super) fn toggle_picking(&mut self, id: &str, cx: &mut Context<Self>) {
        self.picking = match self.picking.as_deref() {
            Some(current) if current == id => None,
            _ => Some(id.to_string()),
        };
        cx.notify();
    }

    pub(super) fn set_color(
        &mut self,
        marker: &TrackMarker,
        color: MarkerColor,
        cx: &mut Context<Self>,
    ) {
        self.picking = None;
        cx.notify();
        if marker.color.unwrap_or_default() == color {
            return;
        }
        self.edit(cx, |shell, track| {
            update_marker(shell, track, &marker.id, None, Some(color), None)
        });
    }

    pub(super) fn delete(&mut self, id: &str, cx: &mut Context<Self>) {
        self.editing = None;
        self.hovered = None;
        // The bubble goes with the marker, so no hover-out arrives for it.
        self.inside.clear();
        let id = id.to_string();
        self.edit(cx, |shell, track| delete_marker(shell, track, &id));
    }

    fn edit(
        &mut self,
        cx: &mut Context<Self>,
        action: impl FnOnce(
            &mut playhead_model::shell::LibraryShell,
            &str,
        ) -> playhead_model::actions::Change,
    ) {
        let Some(track) = self.track_id(cx) else {
            return;
        };
        self.library.update(cx, |library, cx| {
            library.update(cx, |shell| action(shell, &track))
        });
    }

    /// Clicking the name swaps it for a field with the name selected.
    pub(super) fn start_editing(
        &mut self,
        marker: &TrackMarker,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let label = marker.label.clone();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(label));
        let events = cx.subscribe_in(&input, window, |this, _, event, _, cx| match event {
            InputEvent::PressEnter { .. } | InputEvent::Blur => this.finish_editing(cx),
            _ => {}
        });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.editing = Some(Editing {
            id: marker.id.clone(),
            input,
            cancel: false,
            _events: events,
        });
        cx.notify();
    }

    pub(super) fn cancel_editing(&mut self, cx: &mut Context<Self>) {
        if let Some(editing) = &mut self.editing {
            editing.cancel = true;
        }
        self.finish_editing(cx);
    }

    fn finish_editing(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.take() else {
            return;
        };
        cx.notify();
        if editing.cancel {
            return;
        }
        let label: String = editing
            .input
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(MAX_LABEL)
            .collect();
        let Some(track) = self.track_id(cx) else {
            return;
        };
        let unchanged = self
            .library
            .read(cx)
            .shell()
            .markers(&track)
            .iter()
            .any(|marker| marker.id == editing.id && marker.label == label);
        if label.is_empty() || unchanged {
            return;
        }
        let id = editing.id;
        self.edit(cx, |shell, track| {
            update_marker(shell, track, &id, Some(&label), None, None)
        });
    }

    fn flag(
        &self,
        marker: &TrackMarker,
        slot: Option<u8>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (hover_id, time) = (marker.id.clone(), marker.time);
        div()
            .id(SharedString::from(format!("marker-flag-{}", marker.id)))
            .absolute()
            .top_0()
            .left(px(-FLAG_LEFT))
            .w(px(FLAG_WIDTH))
            .h(px(FLAG_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded_b(px(FLAG_RADIUS))
            .bg(theme::marker_color(marker.color))
            .cursor_pointer()
            .when_some(slot, |flag, slot| {
                flag.font_family(theme::mono_family())
                    .text_size(px(9.0))
                    .line_height(px(9.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(flag_digit_color(marker.color))
                    .child(slot.to_string())
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                this.hover(&hover_id, Part::Flag, *hovered, cx)
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.seek(time, cx);
            }))
            .child(crate::window::native_layers::waveform_cutout([
                0.0,
                0.0,
                FLAG_RADIUS,
                FLAG_RADIUS,
            ]))
    }
}

/// Keep half a flag free on either side of its centre. The leading spacer shrinks
/// against the fixed trailing inset when a cue is near the end of the strip.
fn flag_anchor(position: f32, child: impl IntoElement) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .flex()
        .child(div().w(relative(position)).min_w(px(FLAG_LEFT)))
        .child(div().relative().flex_none().w(px(0.0)).child(child))
        .child(div().flex_none().w(px(FLAG_RIGHT)))
}

impl Render for MarkerLayer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let playback = self.playback.read(cx);
        let status = playback.status();
        let track = playback.track();
        let duration = if status.duration > 0.0 {
            status.duration
        } else {
            track.map_or(0.0, |track| track.duration)
        };
        let markers = match track {
            Some(track) if duration > 0.0 => {
                self.library.read(cx).shell().markers(&track.id).to_vec()
            }
            _ => Vec::new(),
        };
        let layer = cx.entity();
        let slots = marker_slot_map(&markers);
        let mut lines = div().absolute().inset_0();
        let mut flags = Vec::with_capacity(markers.len());
        let mut bubbles = Vec::new();
        for (marker, slot) in markers.iter().zip(slots) {
            let position = (marker.time / duration).clamp(0.0, 1.0) as f32;
            lines = lines.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(position))
                    .when(position > 0.0, |line| line.ml(px(-1.0)))
                    .w(px(1.0))
                    .opacity(LINE_OPACITY)
                    .bg(theme::marker_color(marker.color))
                    .child(crate::window::native_layers::waveform_cutout([0.0; 4])),
            );
            flags.push(flag_anchor(position, self.flag(marker, slot, cx)));
            if self.hovered.as_deref() == Some(&marker.id)
                || self.picking.as_deref() == Some(&marker.id)
                || self
                    .editing
                    .as_ref()
                    .is_some_and(|edit| edit.id == marker.id)
            {
                bubbles.push(flag_anchor(
                    position,
                    Bubble::new(marker.clone(), slot, position, layer.clone()),
                ));
            }
        }
        // Paint and hit-test every open bubble above all flags, regardless of cue order.
        lines.children(flags).children(bubbles)
    }
}
