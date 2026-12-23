//! Decides which tooltip is up and draws it, once per window.
//!
//! GPUI's own `.tooltip()` calls `Window::refresh` each time a tooltip shows or hides, which
//! throws away every cached view and lays the whole window out again, twice per button the
//! pointer crosses (#119). Here a trigger only reports that the pointer is over it, and showing
//! or hiding notifies this small view alone, so the sidebar and the track list stay cached.
//!
//! Each window that has tooltips draws [`layer`] in its root.

use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::{
    canvas, deferred, div, prelude::*, AnyElement, App, Bounds, Context, DispatchPhase, ElementId,
    Entity, Global, Hitbox, IntoElement, MouseDownEvent, MouseExitEvent, MouseMoveEvent,
    ParentElement, Pixels, Point, Render, ScrollEvent, SharedString, Styled, Task, Window,
    WindowId,
};

use super::tooltip::{self, Place};

/// Over menus and dialogs, and painted last, so its listener hears about the pointer after every
/// trigger has.
const PRIORITY: usize = 20;

/// An element with a tooltip, as it was last laid out. Its id and bounds tell it from the others:
/// rows repeat ids, but never in the same place.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Trigger {
    pub id: ElementId,
    pub bounds: Bounds<Pixels>,
    pub text: SharedString,
    pub place: Place,
    pub delay: Duration,
    /// Its click opens a dialog, so a press keeps the tooltip away until the pointer leaves.
    pub hides_on_press: bool,
}

impl Trigger {
    fn is(&self, other: &Self) -> bool {
        self.id == other.id && self.bounds == other.bounds
    }
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Waiting(Trigger, #[allow(dead_code)] Task<()>),
    Shown(Trigger, Point<Pixels>),
    Dismissed(Trigger),
}

impl State {
    fn trigger(&self) -> Option<&Trigger> {
        match self {
            Self::Idle => None,
            Self::Waiting(trigger, _) | Self::Shown(trigger, _) | Self::Dismissed(trigger) => {
                Some(trigger)
            }
        }
    }

    fn is_shown(&self) -> bool {
        matches!(self, Self::Shown(..))
    }
}

/// What a pointer move means for the current tooltip.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Stay,
    Leave,
    Enter,
}

fn step(current: Option<&Trigger>, hovered: Option<&Trigger>) -> Step {
    match (current, hovered) {
        (None, None) => Step::Stay,
        (Some(current), Some(hovered)) if current.is(hovered) => Step::Stay,
        (_, Some(_)) => Step::Enter,
        (Some(_), None) => Step::Leave,
    }
}

#[derive(Default)]
pub struct TooltipHost {
    state: State,
    /// The trigger under the pointer, reported while a move is dispatched.
    hovered: Option<(Trigger, Hitbox)>,
    /// The current trigger's hitbox in the latest frame.
    hitbox: Option<Hitbox>,
}

#[derive(Default)]
struct Hosts(HashMap<WindowId, Entity<TooltipHost>>);

impl Global for Hosts {}

fn host(window: &Window, cx: &mut App) -> Entity<TooltipHost> {
    let id = window.window_handle().window_id();
    if let Some(host) = cx.try_global::<Hosts>().and_then(|hosts| hosts.0.get(&id)) {
        return host.clone();
    }
    let live: Vec<WindowId> = cx.windows().iter().map(|window| window.window_id()).collect();
    let host = cx.new(|_| TooltipHost::default());
    let hosts = &mut cx.default_global::<Hosts>().0;
    hosts.retain(|id, _| live.contains(id));
    hosts.insert(id, host.clone());
    host
}

/// The window's tooltip, for its root view to draw over everything else.
pub fn layer(window: &Window, cx: &mut App) -> Entity<TooltipHost> {
    host(window, cx)
}

/// The invisible layer that makes the element it fills a trigger.
pub(super) fn sensor(
    id: ElementId,
    text: SharedString,
    place: Place,
    delay: Duration,
    hides_on_press: bool,
) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let trigger = Trigger {
                id,
                bounds,
                text,
                place,
                delay,
                hides_on_press,
            };
            let hitbox = window.insert_hitbox(bounds, Default::default());
            let host = host(window, cx);
            host.update(cx, |host, cx| host.laid_out(&trigger, &hitbox, cx));
            (host, trigger, hitbox)
        },
        |_, (host, trigger, hitbox), window, _| {
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture
                    && event.pressed_button.is_none()
                    && hitbox.is_hovered(window)
                {
                    host.update(cx, |host, _| {
                        host.hovered = Some((trigger.clone(), hitbox.clone()))
                    });
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

impl TooltipHost {
    /// A trigger was laid out again: follow its hitbox, and its label (Show → Hide equalizer).
    fn laid_out(&mut self, trigger: &Trigger, hitbox: &Hitbox, cx: &mut Context<Self>) {
        if !self.state.trigger().is_some_and(|now| now.is(trigger)) {
            return;
        }
        self.hitbox = Some(hitbox.clone());
        let relabelled = match &mut self.state {
            State::Shown(now, _) if now.text != trigger.text => {
                now.text = trigger.text.clone();
                true
            }
            State::Waiting(now, _) => {
                now.text = trigger.text.clone();
                false
            }
            _ => false,
        };
        if relabelled {
            // A frame is being drawn, and GPUI drops a notify made during one.
            let host = cx.entity().downgrade();
            cx.defer(move |cx| {
                let _ = host.update(cx, |_, cx| cx.notify());
            });
        }
    }

    fn pointer_moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hovered = self.hovered.take();
        match step(
            self.state.trigger(),
            hovered.as_ref().map(|(trigger, _)| trigger),
        ) {
            Step::Stay => {}
            Step::Leave => self.set(State::Idle, cx),
            Step::Enter => {
                let Some((trigger, hitbox)) = hovered else {
                    return;
                };
                self.hitbox = Some(hitbox);
                let delay = trigger.delay;
                let task = cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(delay).await;
                    let _ = this.update_in(cx, |this, window, cx| this.show(window, cx));
                });
                self.set(State::Waiting(trigger, task), cx);
            }
        }
    }

    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let State::Waiting(trigger, _) = &self.state {
            let shown = State::Shown(trigger.clone(), window.mouse_position());
            self.set(shown, cx);
        }
    }

    fn pressed(&mut self, cx: &mut Context<Self>) {
        let next = match self.state.trigger() {
            Some(trigger) if trigger.hides_on_press => State::Dismissed(trigger.clone()),
            _ => State::Idle,
        };
        self.set(next, cx);
    }

    /// Redraws only when a tooltip appears or goes.
    fn set(&mut self, state: State, cx: &mut Context<Self>) {
        let redraw = self.state.is_shown() || state.is_shown();
        self.state = state;
        if redraw {
            cx.notify();
        }
    }

    /// The trigger can go without the pointer moving: its row scrolls away, or a dialog opens
    /// over it.
    fn drop_if_covered(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.state.is_shown() || self.hitbox.as_ref().is_some_and(|hit| hit.is_hovered(window))
        {
            return;
        }
        let host = cx.entity().downgrade();
        cx.defer(move |cx| {
            let _ = host.update(cx, |host, cx| {
                if host.state.is_shown() {
                    host.set(State::Idle, cx);
                }
            });
        });
    }

    fn pill(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let State::Shown(trigger, pointer) = &self.state else {
            return None;
        };
        Some(tooltip::pill(trigger, *pointer, window, cx))
    }
}

impl Render for TooltipHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let host = cx.entity();
        div()
            .absolute()
            .children(
                self.pill(window, cx)
                    .map(|pill| deferred(pill).with_priority(PRIORITY)),
            )
            .child(
                deferred(
                    canvas(
                        |_, _, _| {},
                        move |_, _, window, cx| {
                            host.update(cx, |host, cx| host.drop_if_covered(window, cx));
                            listen(&host, window);
                        },
                    )
                    .absolute()
                    .size_0(),
                )
                .with_priority(PRIORITY),
            )
    }
}

fn listen(host: &Entity<TooltipHost>, window: &mut Window) {
    let (moved, exited, pressed, scrolled) =
        (host.clone(), host.clone(), host.clone(), host.clone());
    window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture {
            moved.update(cx, |host, cx| host.pointer_moved(window, cx));
        }
    });
    window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture {
            exited.update(cx, |host, cx| host.set(State::Idle, cx));
        }
    });
    window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture {
            pressed.update(cx, |host, cx| host.pressed(cx));
        }
    });
    window.on_mouse_event(move |_: &ScrollEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture {
            scrolled.update(cx, |host, cx| host.set(State::Idle, cx));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::tooltip::Side;
    use gpui_kit::{point, px, size};

    fn trigger(id: &'static str, top: f32) -> Trigger {
        Trigger {
            id: ElementId::Name(id.into()),
            bounds: Bounds::new(point(px(0.0), px(top)), size(px(28.0), px(28.0))),
            text: "Label".into(),
            place: Place::Beside(Side::Top, 8.0),
            delay: Duration::from_millis(200),
            hides_on_press: false,
        }
    }

    #[test]
    fn moving_within_a_trigger_changes_nothing() {
        let mut relabelled = trigger("sound", 0.0);
        relabelled.text = "Hide sound".into();
        assert_eq!(
            step(Some(&trigger("sound", 0.0)), Some(&relabelled)),
            Step::Stay
        );
        assert_eq!(step(None, None), Step::Stay);
    }

    #[test]
    fn rows_with_the_same_id_are_different_triggers() {
        let (first, second) = (trigger("heart", 0.0), trigger("heart", 40.0));
        assert_eq!(step(Some(&first), Some(&second)), Step::Enter);
        assert_eq!(step(None, Some(&second)), Step::Enter);
        assert_eq!(step(Some(&second), None), Step::Leave);
    }

    #[test]
    fn only_showing_and_hiding_redraws() {
        let waiting = State::Waiting(trigger("cast", 0.0), Task::ready(()));
        assert!(!waiting.is_shown());
        assert!(!State::Dismissed(trigger("cast", 0.0)).is_shown());
        assert!(State::Shown(trigger("cast", 0.0), Point::default()).is_shown());
    }
}
