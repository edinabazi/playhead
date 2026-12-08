//! The transparency slider (the design system's Slider): a 3 px `line_strong` rail, the filled
//! part and a 14 px thumb in `ink`, the thumb growing to 1.15 while held, and the value beside
//! it in a muted caption. Dragging previews the window live; letting go saves it.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    canvas, div, prelude::*, px, relative, AnyElement, AppContext, Bounds, Context, DragMoveEvent,
    ElementId, IntoElement, MouseButton, ParentElement, Pixels, Render, Styled, Window,
};
use playhead_model::settings::TRANSPARENCY_RANGE;

use super::dialog::SettingsDialog;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::glide::glide;

const WIDTH: f32 = 160.0;
const RAIL: f32 = 3.0;
const THUMB: f32 = 14.0;
const HELD_SCALE: f32 = 1.15;
/// Tall enough to grab comfortably; the rail sits in its middle.
const HIT_HEIGHT: f32 = 20.0;
const VALUE_WIDTH: f32 = 36.0;

/// What the slider drags; it draws nothing.
#[derive(Clone)]
struct TransparencyDrag;

impl Render for TransparencyDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// The value under `x`, across the thumb's travel.
fn value_at(x: Pixels, bounds: Bounds<Pixels>) -> f64 {
    let usable = (f32::from(bounds.size.width) - THUMB).max(1.0);
    let fraction = (f32::from(x - bounds.left() - px(THUMB / 2.0)) / usable).clamp(0.0, 1.0);
    let (min, max) = TRANSPARENCY_RANGE;
    (min + f64::from(fraction) * (max - min)).round()
}

impl SettingsDialog {
    fn drag_transparency(&mut self, value: f64, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging_transparency = Some(value);
        (self.hooks.preview_transparency)(Some(value), window, cx);
        cx.notify();
    }

    /// Saves the held value and hands the window back to the saved one.
    pub(super) fn commit_transparency(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(value) = self.dragging_transparency.take() else {
            return;
        };
        self.set(cx, |settings| settings.appearance.app_transparency = value);
        (self.hooks.preview_transparency)(None, window, cx);
    }
}

pub fn slider(
    this: &SettingsDialog,
    window: &mut Window,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let (min, max) = TRANSPARENCY_RANGE;
    let value = this
        .dragging_transparency
        .unwrap_or(this.saved(cx).appearance.app_transparency)
        .clamp(min, max);
    let fraction = ((value - min) / (max - min)).clamp(0.0, 1.0) as f32;
    let held = this.previewing();
    let scale = glide(
        ElementId::Name("transparency-thumb".into()),
        if held { f64::from(HELD_SCALE) } else { 1.0 },
        theme::curves::quick(),
        window,
        cx,
    );
    let thumb = THUMB * scale;
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let measured = bounds.clone();
    // Thumb centres run from `THUMB / 2` to `WIDTH - THUMB / 2`.
    let travel = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(THUMB / 2.0))
        .right(px(THUMB / 2.0));
    let rail = div()
        .absolute()
        .left_0()
        .right_0()
        .top(px((HIT_HEIGHT - RAIL) / 2.0))
        .h(px(RAIL))
        .rounded(px(theme::RADIUS_FULL))
        .bg(theme::line_strong())
        .child(
            div()
                .h_full()
                .w(relative(fraction))
                .rounded(px(theme::RADIUS_FULL))
                .bg(theme::ink()),
        );
    let knob = travel.child(
        div()
            .absolute()
            .top(px((HIT_HEIGHT - thumb) / 2.0))
            .left(relative(fraction))
            .ml(px(-thumb / 2.0))
            .size(px(thumb))
            .rounded(px(theme::RADIUS_FULL))
            .bg(theme::ink()),
    );
    let area = div()
        .id("transparency-track")
        .relative()
        .w(px(WIDTH))
        .h(px(HIT_HEIGHT))
        .child(
            canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
                .absolute()
                .size_full(),
        )
        .child(rail)
        .child(knob)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                this.drag_transparency(value_at(event.position.x, bounds.get()), window, cx);
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| this.commit_transparency(window, cx)),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| this.commit_transparency(window, cx)),
        )
        .on_drag(TransparencyDrag, |_, _, _, cx| cx.new(|_| TransparencyDrag))
        .on_drag_move(cx.listener(
            move |this, event: &DragMoveEvent<TransparencyDrag>, window, cx| {
                let value = value_at(event.event.position.x, event.bounds);
                this.drag_transparency(value, window, cx);
            },
        ));
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(theme::SPACE_4))
        .child(area)
        .child(
            div()
                .w(px(VALUE_WIDTH))
                .flex()
                .justify_end()
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child(format!("{value}%")),
        )
        .into_any_element()
}
