//! `tooltip.tsx`: a small `glass` label beside its trigger (above by default), normally shown
//! after 200 ms, kept 16 px inside the window, and sliding 3 px into place as it fades in
//! on spring 520/36/0.72. GPUI places tooltips at the pointer, so the pill is anchored to the
//! trigger's bounds instead; it leaves at once (GPUI drops it) and without the 0.96 scale.
//! A label that changes while the pill is up (Show → Hide equalizer) changes in the pill too.
//! GPUI drops the pill on any press; it comes back when the pointer next moves.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    anchored, canvas, div, point, prelude::*, px, Anchor, AnyView, App, Bounds, BoxShadow, Context,
    ElementId, Entity, IntoElement, ParentElement, Pixels, Render, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use playhead_model::motion::Transition;
use playhead_model::settings::TooltipDelay;

use super::motion::{self, Track};
use crate::theme::{self, TextStyle, TypeStyled};

const DELAY: Duration = Duration::from_millis(200);
const MARGIN: f32 = 16.0;

// Fixed tooltips are built without an App context, on the same UI thread as the other controls.
thread_local! {
    static DELAY_OVERRIDE: Cell<Option<Duration>> = const { Cell::new(None) };
}

pub fn set_delay(preference: TooltipDelay, cx: &mut App) {
    let delay = preference.duration();
    if DELAY_OVERRIDE.replace(delay) != delay {
        cx.refresh_windows();
    }
}

// GPUI prepaints the visible tooltip before painting the window. Record its final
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

struct TrackedComponentTooltip {
    inner: AnyView,
}

impl Render for TrackedComponentTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().relative().child(self.inner.clone()).child(tooltip_bounds())
    }
}

/// Keep GPUI's own timing for pointer tooltips unless the longer delay is enabled.
pub fn component_tooltip<E: StatefulInteractiveElement + FluentBuilder>(
    element: E,
    text: impl Into<SharedString>,
) -> E {
    let text: SharedString = text.into();
    element
        .tooltip(move |window, cx| {
            let inner = gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx);
            cx.new(|_| TrackedComponentTooltip { inner }).into()
        })
        .when_some(DELAY_OVERRIDE.get(), |el, delay| {
            el.tooltip_show_delay(delay)
        })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Top,
    Bottom,
}

/// A trigger's current label and bounds, kept across renders so an open pill follows them.
struct Slot {
    text: SharedString,
    bounds: Bounds<Pixels>,
    /// Set by a press on a trigger whose click opens a dialog (the renderer's tooltip hides on
    /// blur); cleared once the pointer leaves the trigger. GPUI itself drops a shown tooltip on
    /// any press, so this only stops one from appearing just after the click.
    dismissed: bool,
}

enum Source {
    Live(Entity<Slot>),
    Fixed(SharedString, Bounds<Pixels>),
}

struct TooltipView {
    source: Source,
    side: Side,
    offset: f32,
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

impl Render for TooltipView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (text, trigger) = match &self.source {
            Source::Live(slot) => {
                let slot = slot.read(cx);
                if slot.dismissed {
                    return div().into_any_element();
                }
                (slot.text.clone(), slot.bounds)
            }
            Source::Fixed(text, bounds) => (text.clone(), *bounds),
        };
        // Radix keeps the pill `MARGIN` inside the window; GPUI's snap only moves it once it
        // crosses the edge, so the centre is clamped here from the pill's measured width.
        let half = width(&text, window) / 2.0;
        let viewport = f32::from(window.viewport_size().width);
        let centre = f32::from(trigger.center().x);
        let centre = if viewport > 2.0 * (MARGIN + half) {
            centre.clamp(MARGIN + half, viewport - MARGIN - half)
        } else {
            centre
        };
        let (anchor, at, rise) = match self.side {
            Side::Top => (
                Anchor::BottomCenter,
                point(px(centre), trigger.top() - px(self.offset)),
                3.0,
            ),
            Side::Bottom => (
                Anchor::TopCenter,
                point(px(centre), trigger.bottom() + px(self.offset)),
                -3.0,
            ),
        };
        let spring = Transition::physics(520.0, 36.0, 0.72);
        let pill = div()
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
            .child(text)
            .child(tooltip_bounds());
        let pill = if motion::reduced(cx) || crate::window::native_layers::SUPPORTED {
            pill.into_any_element()
        } else {
            motion::together(
                pill,
                "tooltip-in",
                vec![Track::movement(spring), Track::fade(spring)],
                cx,
                move |pill, index, p| match index {
                    0 => pill.top(px(rise * (1.0 - p))),
                    _ => pill.opacity(p.clamp(0.0, 1.0)),
                },
            )
            .into_any_element()
        };
        anchored()
            .position(at)
            .anchor(anchor)
            .snap_to_window_with_margin(px(MARGIN))
            .child(pill)
            .into_any_element()
    }
}

/// Gives `element` a tooltip `offset` px off its `side`, whose text follows `text` while it is
/// open. With `hides_on_press` (buttons that open a dialog) it stays away after a click until
/// the pointer leaves. A measuring layer is added behind the element's children.
pub fn tooltip<E>(
    element: E,
    text: impl Into<SharedString>,
    placement: (Side, f32),
    hides_on_press: bool,
    window: &mut Window,
    cx: &mut App,
) -> E
where
    E: StatefulInteractiveElement + ParentElement + Styled,
{
    tooltip_with_delay(element, text, placement, hides_on_press, DELAY, window, cx)
}

/// Like [`tooltip`], with a custom hover delay (e.g. a longer delay for dense list rows).
pub fn tooltip_with_delay<E>(
    mut element: E,
    text: impl Into<SharedString>,
    (side, offset): (Side, f32),
    hides_on_press: bool,
    delay: Duration,
    window: &mut Window,
    cx: &mut App,
) -> E
where
    E: StatefulInteractiveElement + ParentElement + Styled,
{
    let text = text.into();
    let id = element
        .interactivity()
        .element_id
        .clone()
        .map_or_else(|| "tooltip".to_string(), |id| format!("{id}-tooltip"));
    let slot = window.use_keyed_state(ElementId::Name(id.into()), cx, |_, _| Slot {
        text: text.clone(),
        bounds: Bounds::default(),
        dismissed: false,
    });
    slot.update(cx, |slot, cx| {
        if slot.text != text {
            slot.text = text;
            cx.notify();
        }
    });
    let (measured, pressed) = (slot.clone(), slot.clone());
    if hides_on_press {
        element = element.on_mouse_down(gpui_kit::MouseButton::Left, move |_, _, cx| {
            pressed.update(cx, |slot, cx| {
                slot.dismissed = true;
                cx.notify();
            })
        });
    }
    element
        .child(
            canvas(
                move |bounds, window, cx| {
                    let away = !bounds.contains(&window.mouse_position());
                    measured.update(cx, |slot, _| {
                        slot.bounds = bounds;
                        slot.dismissed &= !away;
                    })
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .tooltip(move |_, cx| -> AnyView {
            let slot = slot.clone();
            cx.new(|cx| {
                cx.observe(&slot, |_, _, cx| cx.notify()).detach();
                TooltipView {
                    source: Source::Live(slot),
                    side,
                    offset,
                }
            })
            .into()
        })
        .tooltip_show_delay(DELAY_OVERRIDE.get().unwrap_or(delay))
}

/// [`tooltip`] for a label that never changes while shown, where no window is at hand.
pub fn tooltip_fixed<E>(element: E, text: impl Into<SharedString>, side: Side, offset: f32) -> E
where
    E: StatefulInteractiveElement + ParentElement + Styled,
{
    let text = text.into();
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let measured = bounds.clone();
    element
        .child(
            canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {})
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
        )
        .tooltip(move |_, cx| -> AnyView {
            let source = Source::Fixed(text.clone(), bounds.get());
            cx.new(|_| TooltipView {
                source,
                side,
                offset,
            })
            .into()
        })
        .tooltip_show_delay(DELAY_OVERRIDE.get().unwrap_or(DELAY))
}
