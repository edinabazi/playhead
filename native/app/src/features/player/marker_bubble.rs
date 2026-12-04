//! The bubble over a hovered marker (`WaveformMarkers.tsx`): colour dot, name (click to rename),
//! time and delete; the dot swaps the name for the eight colours.

use gpui_kit::component::input::Input;
use gpui_kit::component::{Sizable, Size};
use gpui_kit::{
    div, prelude::*, px, rgba, App, Entity, FontWeight, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, RenderOnce, SharedString, Styled, Window,
};
use playhead_model::format;
use playhead_model::records::{MarkerColor, TrackMarker};

use super::markers::{MarkerLayer, Part};
use crate::theme;
use crate::widgets::icon::{icon, Icon};

#[derive(IntoElement)]
pub struct Bubble {
    marker: TrackMarker,
    /// Where the marker sits, 0–1: past three quarters the bubble opens to the left.
    position: f32,
    layer: Entity<MarkerLayer>,
}

impl Bubble {
    pub fn new(marker: TrackMarker, position: f32, layer: Entity<MarkerLayer>) -> Self {
        Self {
            marker,
            position,
            layer,
        }
    }

    fn round_button(id: &str) -> gpui_kit::Stateful<gpui_kit::Div> {
        div()
            .id(SharedString::from(id.to_string()))
            .flex()
            .flex_none()
            .size(px(16.0))
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(|style| style.bg(theme::white(0.10)))
    }

    fn swatches(&self) -> impl IntoElement {
        let current = self.marker.color.unwrap_or_default();
        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .children(MarkerColor::ALL.into_iter().map(|color| {
                let (layer, marker) = (self.layer.clone(), self.marker.clone());
                let selected = color == current;
                div()
                    .id(SharedString::from(format!("swatch-{color:?}")))
                    .size(px(14.0))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(theme::marker_color(Some(color)))
                    .when(selected, |swatch| {
                        swatch.border_2().border_color(theme::white(0.8))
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
            // The field is 20 px tall at its smallest; the negative margin keeps the bubble's height.
            return div()
                .my(px(-5.0))
                .rounded(px(4.0))
                .bg(theme::white(0.10))
                .border_1()
                .border_color(theme::primary_alpha(0.6))
                .px(px(4.0))
                .on_key_down(move |event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        layer.update(cx, |layer, cx| layer.cancel_editing(cx));
                    }
                })
                .child(
                    Input::new(&input)
                        .appearance(false)
                        .with_size(Size::XSmall)
                        .w(px(chars as f32 * 6.5))
                        .px_0()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::foreground()),
                )
                .into_any_element();
        }
        let (layer, marker) = (self.layer.clone(), self.marker.clone());
        div()
            .id("marker-name")
            .cursor_text()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme::foreground())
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
            .child(div().size(px(10.0)).rounded_full().bg(color))
            .on_click(move |_, _, cx| {
                pick_layer.update(cx, |layer, cx| layer.toggle_picking(&pick_id, cx))
            });
        let body = if picking {
            self.swatches().into_any_element()
        } else {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(self.name(cx))
                .child(
                    div()
                        .text_color(theme::text_secondary())
                        .child(format::duration(self.marker.time)),
                )
                .child(
                    Self::round_button("marker-delete")
                        .child(icon(Icon::X, 10.0, theme::text_secondary()))
                        .on_click(move |_, _, cx| {
                            delete_layer.update(cx, |layer, cx| layer.delete(&delete_id, cx))
                        }),
                )
                .into_any_element()
        };
        div()
            .id(SharedString::from(format!("marker-bubble-{id}")))
            .absolute()
            .top_0()
            .map(|bubble| {
                if self.position > 0.75 {
                    bubble.right(px(3.0))
                } else {
                    bubble.left(px(3.0))
                }
            })
            .flex()
            .items_center()
            .gap(px(6.0))
            .whitespace_nowrap()
            .rounded(px(8.0))
            .border_1()
            .border_color(theme::white(0.10))
            .bg(rgba(0x0a0a_0ae6))
            .py(px(4.0))
            .pl(px(8.0))
            .pr(px(4.0))
            .text_size(px(11.0))
            .line_height(px(11.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_hover(move |hovered, _, cx| {
                hover_layer.update(cx, |layer, cx| {
                    layer.hover(&hover_id, Part::Bubble, *hovered, cx)
                })
            })
            .child(dot)
            .child(body)
    }
}
