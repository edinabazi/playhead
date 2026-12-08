//! `QueuePanel.tsx`'s entrances (`lib/motion-variants.ts`): the content fades in, its two
//! sections rise one after the other, and every row rises as it mounts, including rows that
//! scroll into view and rows added later. Scale and blur are left out (GPUI has neither).

use gpui_kit::{px, AnimationExt, AnyElement, App, ElementId, IntoElement, SharedString, Styled};
use playhead_model::motion::{CubicBezier, Transition};

use crate::widgets::motion::{self, Track};

/// `delayChildren` and `staggerChildren`: Now Playing at +0.03 s, Up Next at +0.075 s.
pub const NOW_PLAYING_DELAY: f64 = 0.03;
pub const UP_NEXT_DELAY: f64 = 0.075;

/// `panelContentVariants`: a typeless opacity, Framer's default 0.3 s tween.
fn content() -> Transition {
    Transition::tween(0.3, CubicBezier(0.25, 0.1, 0.35, 1.0))
}

/// `panelSectionVariants` and the empty state's y.
fn section() -> Transition {
    Transition::physics(520.0, 38.0, 0.76)
}

/// `panelItemVariants`.
fn item() -> Transition {
    Transition::physics(560.0, 38.0, 0.68)
}

fn id(name: &str, key: u64) -> ElementId {
    ElementId::NamedInteger(SharedString::from(name.to_string()), key)
}

/// Opacity 0 → 1 and y `from` → 0, started `delay` late.
fn rise<E>(
    element: E,
    id: ElementId,
    from: f32,
    moves: Transition,
    fade: f64,
    delay: f64,
    cx: &App,
) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    if motion::reduced(cx) {
        return element.into_any_element();
    }
    let tracks = vec![
        Track::movement(moves).delayed(delay),
        Track::fade(Transition::duration(fade)).delayed(delay),
    ];
    motion::together(
        element,
        id,
        tracks,
        cx,
        move |element, index, p| match index {
            0 => element.top(px(from * (1.0 - p))),
            _ => element.opacity(p.clamp(0.0, 1.0)),
        },
    )
    .into_any_element()
}

/// "Drop tracks here to build a queue.": `{ opacity 0, y 8 }` → `{ 1, 0 }`.
pub fn empty<E: IntoElement + Styled + 'static>(element: E, key: u64, cx: &App) -> AnyElement {
    rise(
        element.relative(),
        id("queue-empty", key),
        8.0,
        section(),
        0.16,
        0.0,
        cx,
    )
}

/// The content wrapper's fade.
pub fn content_fade<E: IntoElement + Styled + 'static>(
    element: E,
    key: u64,
    cx: &App,
) -> AnyElement {
    if motion::reduced(cx) {
        return element.into_any_element();
    }
    element
        .with_animation(
            id("queue-content", key),
            motion::animation(content()),
            |element, p| element.opacity(p.clamp(0.0, 1.0)),
        )
        .into_any_element()
}

/// A section: `{ opacity 0, y 10 }` → `{ 1, 0 }` after its delay.
pub fn section_rise<E: IntoElement + Styled + 'static>(
    element: E,
    name: &str,
    key: u64,
    delay: f64,
    cx: &App,
) -> AnyElement {
    rise(
        element.relative(),
        id(name, key),
        10.0,
        section(),
        0.16,
        delay,
        cx,
    )
}

/// A row or the "No upcoming tracks." box: `{ opacity 0, y 8 }` → `{ 1, 0 }`. `delay` is what
/// is left of its section's delay when it mounts.
pub fn item_rise<E: IntoElement + Styled + 'static>(
    element: E,
    name: &str,
    key: u64,
    delay: f64,
    cx: &App,
) -> AnyElement {
    rise(
        element.relative(),
        id(name, key),
        8.0,
        item(),
        0.14,
        delay.max(0.0),
        cx,
    )
}
