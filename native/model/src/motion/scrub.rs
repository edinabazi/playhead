//! The volume scrubber's motion (`SliderComfortable`, scrubber variant): the fill springs to
//! clicks and outside changes but follows a drag directly, the icon and value light up while
//! hovered, a tint spans from the fill to the pointer, and a value bubble appears over the
//! pointer 100 ms after it arrives.

use super::{Animated, Transition};

const BUBBLE_DELAY: f64 = 0.1;

#[derive(Clone, Debug, PartialEq)]
struct Bubble {
    at: f64,
    value: f64,
    opacity: Animated,
    y: Animated,
    leaving: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scrub {
    hovered: bool,
    pressed: bool,
    dragging: bool,
    /// The pointer, as a fraction of the width.
    pointer: Option<f64>,
    hovered_at: f64,
    fill: Animated,
    lit: Animated,
    preview: Animated,
    bubble: Option<Bubble>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScrubFrame {
    pub fill: f32,
    /// 0 muted colour, 1 foreground.
    pub lit: f32,
    /// The tint's left edge and width, as fractions.
    pub preview: (f32, f32),
    pub preview_opacity: f32,
    /// The bubble's position (fraction), value in percent, opacity and y offset.
    pub bubble: Option<(f32, f64, f32, f32)>,
    pub animating: bool,
}

impl Scrub {
    pub fn new(fill: f64) -> Self {
        Self {
            hovered: false,
            pressed: false,
            dragging: false,
            pointer: None,
            hovered_at: 0.0,
            fill: Animated::new(fill, Transition::fast()),
            lit: Animated::new(0.0, Transition::fast()),
            preview: Animated::new(0.0, Transition::duration(0.15)),
            bubble: None,
        }
    }

    pub fn hover(&mut self, hovered: bool, now: f64) {
        if hovered && !self.hovered {
            self.hovered_at = now;
        }
        self.hovered = hovered;
        if !hovered {
            self.pointer = None;
        }
    }

    pub fn is_pressed(&self) -> bool {
        self.pressed
    }

    pub fn press(&mut self, _now: f64) {
        self.pressed = true;
    }

    pub fn pointer_at(&mut self, at: f64, dragging: bool) {
        self.pointer = Some(at);
        self.dragging = dragging && self.pressed;
    }

    pub fn release(&mut self) {
        self.pressed = false;
        self.dragging = false;
    }

    /// The frame for a fill of `fill` (0–1) out of `max` (1, or 2 with volume boost).
    pub fn frame(&mut self, fill: f64, max: f64, now: f64, reduced: bool) -> ScrubFrame {
        if self.dragging {
            self.fill.set(fill);
        } else {
            self.fill.animate_to(fill, now);
        }
        self.lit
            .animate_to(f64::from(u8::from(self.hovered || self.pressed)), now);
        let pointing = self.hovered && !self.pressed;
        self.preview
            .animate_to(f64::from(u8::from(pointing && self.pointer.is_some())), now);
        let current = self.fill.value(now);
        let steps = (max * 100.0).max(1.0);
        let snapped = self.pointer.map(|at| (at * steps).round() / steps);
        let preview = snapped.map_or((0.0, 0.0), |snapped| {
            let edge = snapped;
            (current.min(edge) as f32, (edge - current).abs() as f32)
        });
        let waiting = pointing && now - self.hovered_at < BUBBLE_DELAY;
        let show = pointing && !waiting && snapped.is_some();
        self.bubble_frame(show, snapped, max, now, reduced);
        let bubble = self.bubble.as_ref().map(|bubble| {
            (
                bubble.at as f32,
                bubble.value,
                bubble.opacity.value(now).clamp(0.0, 1.0) as f32,
                bubble.y.value(now) as f32,
            )
        });
        let animating = !self.fill.is_done(now)
            || !self.lit.is_done(now)
            || !self.preview.is_done(now)
            || waiting
            || self.bubble.is_some_and_animating(now);
        ScrubFrame {
            fill: current.clamp(0.0, 1.0) as f32,
            lit: self.lit.value(now).clamp(0.0, 1.0) as f32,
            preview,
            preview_opacity: self.preview.value(now).clamp(0.0, 1.0) as f32,
            bubble,
            animating,
        }
    }

    /// `AnimatePresence` for the bubble: `{ opacity 0, y 4 }` → `{ 1, 0 }` on springs.fast,
    /// leaving to `{ 0, 4 }` in 0.1 s.
    fn bubble_frame(&mut self, show: bool, at: Option<f64>, max: f64, now: f64, reduced: bool) {
        match (&mut self.bubble, show, at) {
            (Some(bubble), true, Some(at)) if !bubble.leaving => {
                bubble.at = at;
                bubble.value = at * max * 100.0;
            }
            (_, true, Some(at)) => {
                let y = if reduced {
                    Animated::new(0.0, Transition::fast())
                } else {
                    Animated::enter(4.0, 0.0, now, Transition::fast())
                };
                self.bubble = Some(Bubble {
                    at,
                    value: at * max * 100.0,
                    opacity: Animated::enter(0.0, 1.0, now, Transition::fast()),
                    y,
                    leaving: false,
                });
            }
            (Some(bubble), _, _) => {
                if !bubble.leaving {
                    let out = Transition::duration(0.1);
                    bubble.leaving = true;
                    bubble.opacity.animate_with(0.0, now, out);
                    if reduced {
                        bubble.y.set(4.0);
                    } else {
                        bubble.y.animate_with(4.0, now, out);
                    }
                } else if bubble.opacity.is_done(now) {
                    self.bubble = None;
                }
            }
            (None, _, _) => {}
        }
    }
}

trait Animating {
    fn is_some_and_animating(&self, now: f64) -> bool;
}

impl Animating for Option<Bubble> {
    fn is_some_and_animating(&self, now: f64) -> bool {
        self.as_ref().is_some_and(|bubble| {
            bubble.leaving || !bubble.opacity.is_done(now) || !bubble.y.is_done(now)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_follows_directly_and_clicks_spring() {
        let mut scrub = Scrub::new(0.5);
        scrub.hover(true, 0.0);
        scrub.press(0.0);
        let frame = scrub.frame(0.8, 1.0, 0.0, false);
        assert_eq!(frame.fill, 0.5);
        scrub.pointer_at(0.9, true);
        assert_eq!(scrub.frame(0.9, 1.0, 0.01, false).fill, 0.9);
    }

    #[test]
    fn bubble_waits_then_leaves() {
        let mut scrub = Scrub::new(0.5);
        scrub.hover(true, 0.0);
        scrub.pointer_at(0.25, false);
        assert!(scrub.frame(0.5, 1.0, 0.05, false).bubble.is_none());
        let shown = scrub.frame(0.5, 1.0, 0.5, false);
        let (at, value, _, _) = shown.bubble.expect("bubble");
        assert_eq!((at, value), (0.25, 25.0));
        assert_eq!(shown.preview, (0.25, 0.25));
        scrub.hover(false, 0.6);
        assert!(scrub.frame(0.5, 1.0, 0.6, false).bubble.is_some());
        scrub.frame(0.5, 1.0, 0.8, false);
        assert!(scrub.frame(0.5, 1.0, 0.81, false).bubble.is_none());
    }
}
