//! The bubble over a hovered marker (`WaveformMarkers.tsx`): colour dot, name (click to rename),
//! time and delete; the dot swaps the name for the eight colours.

use gpui_kit::component::input::Input;
use gpui_kit::component::{Sizable, Size};
use gpui_kit::{
    div, prelude::*, px, App, Entity, FontWeight, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, RenderOnce, SharedString, Styled, Window,
};
use playhead_model::format;
use playhead_model::records::{MarkerColor, TrackMarker};

use super::markers::{MarkerLayer, Part, FLAG_LEFT};
use crate::theme;
use crate::widgets::icon::{icon, Icon};
use crate::widgets::surface;

/// The bubble's type: 11 px on an 11 px line, so it hugs the waveform's top edge.
const TEXT: f32 = 11.0;
/// Round 16 px hit areas for the colour dot and delete, and what they hold.
const ROUND_BUTTON: f32 = 16.0;
const DOT: f32 = 10.0;
const DELETE_ICON: f32 = 10.0;
const SWATCH: f32 = 14.0;
/// How far the bubble sits from the marker's line.
const OFFSET: f32 = FLAG_LEFT + 1.0;
/// The rename field is 20 px at its smallest; this keeps the bubble's height while it shows.
const FIELD_PULL: f32 = 5.0;
/// The field's width per character of the name.
const CHAR_WIDTH: f32 = 6.5;
const FIELD_RADIUS: f32 = 4.0;

#[derive(IntoElement)]
pub struct Bubble {
    marker: TrackMarker,
    /// Hot cue shortcut slot (`1..=8`), shown as a compact keycap badge in the bubble.
    slot: Option<u8>,
    /// Where the marker sits, 0–1: past three quarters the bubble opens to the left.
    position: f32,
    layer: Entity<MarkerLayer>,
}

impl Bubble {
    pub fn new(
        marker: TrackMarker,
        slot: Option<u8>,
        position: f32,
        layer: Entity<MarkerLayer>,
    ) -> Self {
        Self {
            marker,
            slot,
            position,
            layer,
        }
    }

    fn round_button(id: &str) -> gpui_kit::Stateful<gpui_kit::Div> {
        div()
            .id(SharedString::from(id.to_string()))
            .flex()
            .flex_none()
            .size(px(ROUND_BUTTON))
            .items_center()
            .justify_center()
            .rounded_full()
            .hover(|style| style.bg(theme::wash()))
    }

    fn swatches(&self) -> impl IntoElement {
        let current = self.marker.color.unwrap_or_default();
        div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_2))
            .children(MarkerColor::ALL.into_iter().map(|color| {
                let (layer, marker) = (self.layer.clone(), self.marker.clone());
                let selected = color == current;
                div()
                    .id(SharedString::from(format!("swatch-{color:?}")))
                    .size(px(SWATCH))
                    .rounded_full()
                    .bg(theme::marker_color(Some(color)))
                    .when(selected, |swatch| {
                        swatch.border_2().border_color(theme::ink())
                    })
                    .on_click(move |_, _, cx| {
                        layer.update(cx, |layer, cx| layer.set_color(&marker, color, cx))
                    })
            }))
    }

    fn name(&self, cx: &App) -> gpui_kit::AnyElement {
        let editing = self
            .layer
            .read(cx)
            .editing
            .as_ref()
            .filter(|edit| edit.id == self.marker.id)
            .map(|edit| edit.input.clone());
        if let Some(input) = editing {
            let chars = input.read(cx).value().chars().count().max(5) + 1;
            let layer = self.layer.clone();
            return div()
                .my(px(-FIELD_PULL))
                .rounded(px(FIELD_RADIUS))
                .bg(theme::frame())
                .border_1()
                .border_color(theme::line_strong())
                .px(px(theme::SPACE_2))
                .on_key_down(move |event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        layer.update(cx, |layer, cx| layer.cancel_editing(cx));
                    }
                })
                .child(
                    Input::new(&input)
                        .appearance(false)
                        .with_size(Size::XSmall)
                        .w(px(chars as f32 * CHAR_WIDTH))
                        .px_0()
                        .text_size(px(TEXT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::ink()),
                )
                .into_any_element();
        }
        let (layer, marker) = (self.layer.clone(), self.marker.clone());
        div()
            .id("marker-name")
            .cursor_text()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme::ink())
            .hover(|style| style.underline())
            .child(self.marker.label.clone())
            .on_click(move |_, window, cx| {
                layer.update(cx, |layer, cx| layer.start_editing(&marker, window, cx))
            })
            .into_any_element()
    }
}

impl RenderOnce for Bubble {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.marker.id.clone();
        let picking = self.layer.read(cx).picking.as_deref() == Some(id.as_str());
        let color = theme::marker_color(self.marker.color);
        let (hover_layer, hover_id) = (self.layer.clone(), id.clone());
        let (pick_layer, pick_id) = (self.layer.clone(), id.clone());
        let (delete_layer, delete_id) = (self.layer.clone(), id.clone());
        let dot = Self::round_button("marker-color")
            .child(div().size(px(DOT)).rounded_full().bg(color))
            .on_click(move |_, _, cx| {
                pick_layer.update(cx, |layer, cx| layer.toggle_picking(&pick_id, cx))
            });
        let body = if picking {
            self.swatches().into_any_element()
        } else {
            let slot = self.slot;
            div()
                .flex()
                .items_center()
                .gap(px(theme::SPACE_2 + theme::SPACE_1))
                .when_some(slot, |row, slot| {
                    row.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .min_w(px(14.0))
                            .h(px(14.0))
                            .px(px(3.0))
                            .rounded(px(3.0))
                            .bg(theme::wash())
                            .font_family(theme::mono_family())
                            .text_size(px(9.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::ink())
                            .child(slot.to_string()),
                    )
                })
                .child(self.name(cx))
                .child(
                    div()
                        .text_color(theme::muted())
                        .child(format::duration(self.marker.time)),
                )
                .child(
                    Self::round_button("marker-delete")
                        .child(icon(Icon::X, DELETE_ICON, theme::muted()))
                        .on_click(move |_, _, cx| {
                            delete_layer.update(cx, |layer, cx| layer.delete(&delete_id, cx))
                        }),
                )
                .into_any_element()
        };
        div()
            .id(SharedString::from(format!("marker-bubble-{id}")))
            .occlude()
            .absolute()
            .top_0()
            .map(|bubble| {
                if self.position > 0.75 {
                    bubble.right(px(OFFSET))
                } else {
                    bubble.left(px(OFFSET))
                }
            })
            .flex()
            .items_center()
            .gap(px(theme::SPACE_2 + theme::SPACE_1))
            .whitespace_nowrap()
            .rounded(px(theme::RADIUS_SM))
            .border_1()
            .border_color(theme::hairline())
            .bg(theme::glass())
            .shadow(surface::floating_shadow())
            .text_color(theme::ink())
            .py(px(theme::SPACE_2))
            .pl(px(theme::SPACE_3))
            .pr(px(theme::SPACE_2))
            .text_size(px(TEXT))
            .line_height(px(TEXT))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_hover(move |hovered, _, cx| {
                hover_layer.update(cx, |layer, cx| {
                    layer.hover(&hover_id, Part::Bubble, *hovered, cx)
                })
            })
            .child(crate::window::native_layers::waveform_cutout([
                theme::RADIUS_SM; 4
            ]))
            .child(dot)
            .child(body)
    }
}
