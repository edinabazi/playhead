//! `tooltip.tsx`: a small `glass` label beside its trigger (above by default), shown after 200 ms
//! and kept 16 px inside the window. It appears and goes at once, without the renderer's slide
//! and fade: every frame of those redrew the window. A label that changes while the pill is up
//! (Show → Hide equalizer) changes in the pill too. A press takes the pill away; it comes back
//! when the pointer next moves. `tooltip_host` decides which one is up.

use std::cell::Cell;
use std::time::Duration;

use gpui_kit::{
    anchored, canvas, div, point, px, Anchor, AnyElement, App, Bounds, BoxShadow,
    ElementId, IntoElement, ParentElement, Pixels, Point, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use playhead_model::settings::TooltipDelay;

use super::tooltip_host::{self, Trigger};
use crate::theme::{self, TextStyle, TypeStyled};

const DELAY: Duration = Duration::from_millis(200);
/// Tooltips at the pointer wait as long as GPUI's own do.
const POINTER_DELAY: Duration = Duration::from_millis(500);
const MARGIN: f32 = 16.0;

// Triggers are built without an App context, on the same UI thread as the other controls.
thread_local! {
    static DELAY_OVERRIDE: Cell<Option<Duration>> = const { Cell::new(None) };
}

pub fn set_delay(preference: TooltipDelay, cx: &mut App) {
    let delay = preference.duration();
    if DELAY_OVERRIDE.replace(delay) != delay {
        cx.refresh_windows();
    }
}

// The visible tooltip is prepainted before the window paints. Record its final
// position (including edge snapping) so only layers underneath it yield to Metal.
fn tooltip_bounds() -> impl IntoElement {
    canvas(
        |bounds, window, cx| {
            #[cfg(target_os = "macos")]
            crate::window::native_layers::host(window, cx).update(cx, |host, _| {
                host.set_tooltip_bounds(bounds.dilate(px(theme::SHADOW_OVERLAY_BLUR / 2.0)));
            });
            #[cfg(not(target_os = "macos"))]
            let _ = (bounds, window, cx);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Place {
    /// This many px off the trigger's side.
    Beside(Side, f32),
    Pointer,
}

/// The pill's width: the Caption medium label, its padding and a 1 px border each side.
fn width(text: &SharedString, window: &Window) -> f32 {
    let mut style = window.text_style();
    style.font_family = theme::sans_family();
    style.font_weight = gpui_kit::FontWeight::MEDIUM;
    let run = style.to_run(text.len());
    let line =
        window
            .text_system()
            .shape_line(text.clone(), px(TextStyle::Caption.size()), &[run], None);
    f32::from(line.width) + 2.0 * (theme::SPACE_3 + 1.0)
}

/// The label for `trigger`, placed and snapped to the window. `pointer` is where the pointer was
/// when it appeared.
pub(super) fn pill(
    trigger: &Trigger,
    pointer: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    match trigger.place {
        Place::Beside(side, offset) => {
            beside(&trigger.text, trigger.bounds, side, offset, window).into_any_element()
        }
        Place::Pointer => {
            let label = gpui_kit::component::tooltip::Tooltip::new(trigger.text.clone())
                .build(window, cx);
            anchored()
                .position(pointer + point(px(1.0), px(1.0)))
                .child(div().relative().child(label).child(tooltip_bounds()))
                .into_any_element()
        }
    }
}

fn beside(
    text: &SharedString,
    trigger: Bounds<Pixels>,
    side: Side,
    offset: f32,
    window: &Window,
) -> impl IntoElement {
    // Radix keeps the pill `MARGIN` inside the window; GPUI's snap only moves it once it
    // crosses the edge, so the centre is clamped here from the pill's measured width.
    let half = width(text, window) / 2.0;
    let viewport = f32::from(window.viewport_size().width);
    let centre = f32::from(trigger.center().x);
    let centre = if viewport > 2.0 * (MARGIN + half) {
        centre.clamp(MARGIN + half, viewport - MARGIN - half)
    } else {
        centre
    };
    let (anchor, y) = match side {
        Side::Top => (Anchor::BottomCenter, trigger.top() - px(offset)),
        Side::Bottom => (Anchor::TopCenter, trigger.bottom() + px(offset)),
    };
    anchored()
        .position(point(px(centre), y))
        .anchor(anchor)
        .snap_to_window_with_margin(px(MARGIN))
        .child(
            div()
                .relative()
                .whitespace_nowrap()
                .rounded(px(theme::RADIUS_SM))
                .border_1()
                .border_color(theme::hairline())
                .bg(theme::glass())
                .px(px(theme::SPACE_3))
                .py(px(theme::SPACE_2))
                .text_style(TextStyle::Caption)
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .text_color(theme::ink())
                .font_family(theme::sans_family())
                .shadow(vec![BoxShadow::new(
                    px(0.0),
                    px(theme::SHADOW_OVERLAY_Y / 2.0),
                    theme::shadow_overlay(),
                )
                .blur_radius(px(theme::SHADOW_OVERLAY_BLUR / 2.0))])
                .child(text.clone())
                .child(tooltip_bounds()),
        )
}

fn attach<E>(
    mut element: E,
    text: SharedString,
    place: Place,
    hides_on_press: bool,
    delay: Duration,
) -> E
where
    E: StatefulInteractiveElement + ParentElement,
{
    let id = element
        .interactivity()
        .element_id
        .clone()
        .unwrap_or_else(|| ElementId::Name("tooltip".into()));
    let delay = DELAY_OVERRIDE.get().unwrap_or(delay);
    element.child(tooltip_host::sensor(id, text, place, delay, hides_on_press))
}

/// Gives `element` a tooltip `offset` px off its `side`, whose text follows `text` while it is
/// open. With `hides_on_press` (buttons that open a dialog) it stays away after a click until
/// the pointer leaves. A measuring layer is added among the element's children.
pub fn tooltip<E>(
    element: E,
    text: impl Into<SharedString>,
    placement: (Side, f32),
    hides_on_press: bool,
) -> E
where
    E: StatefulInteractiveElement + ParentElement,
{
    tooltip_with_delay(element, text, placement, hides_on_press, DELAY)
}

/// Like [`tooltip`], with a custom hover delay (e.g. a longer delay for dense list rows).
pub fn tooltip_with_delay<E>(
    element: E,
    text: impl Into<SharedString>,
    (side, offset): (Side, f32),
    hides_on_press: bool,
    delay: Duration,
) -> E
where
    E: StatefulInteractiveElement + ParentElement,
{
    let place = Place::Beside(side, offset);
    attach(element, text.into(), place, hides_on_press, delay)
}

/// A plain label at the pointer, for elements the renderer gives only a `title`.
pub fn component_tooltip<E>(element: E, text: impl Into<SharedString>) -> E
where
    E: StatefulInteractiveElement + ParentElement,
{
    attach(element, text.into(), Place::Pointer, false, POINTER_DELAY)
}
