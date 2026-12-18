//! `slider.tsx`'s single-thumb `Slider` (the Transparency setting): the thumb springs
//! (`springs.moderate`) to clicks and outside changes and follows a drag directly, a tint spans
//! from the thumb to the pointer while hovering, and the value bubble rides above the thumb
//! while the slider is hovered or pressed.

use super::{Animated, Transition};

#[derive(Clone, Debug, PartialEq)]
struct Bubble {
    opacity: Animated,
    y: Animated,
    leaving: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SliderMotion {
    hovered: bool,
    pressed: bool,
    dragging: bool,
    /// The pointer, as a fraction of the thumb's travel.
    pointer: Option<f64>,
    thumb: Animated,
    preview: Animated,
    bubble: Option<Bubble>,
}

/// A stretch of the thumb's travel, 0–1. An end the pointer snapped to the range's minimum or
/// maximum reaches the track's own edge instead of stopping at the thumb's centre there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub from: f32,
    pub to: f32,
    pub from_edge: bool,
    pub to_edge: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SliderFrame {
    /// The thumb's place along its travel, 0–1.
    pub thumb: f32,
    /// The tint from the thumb to the snapped pointer.
    pub preview: Option<Span>,
    pub preview_opacity: f32,
    /// The bubble's opacity and y offset.
    pub bubble: Option<(f32, f32)>,
    pub animating: bool,
}

impl SliderMotion {
    pub fn new(fraction: f64) -> Self {
        Self {
            hovered: false,
            pressed: false,
            dragging: false,
            pointer: None,
            thumb: Animated::new(fraction, Transition::moderate()),
            preview: Animated::new(0.0, Transition::duration(0.15)),
            bubble: None,
        }
    }

    pub fn hover(&mut self, hovered: bool) {
        self.hovered = hovered;
        if !hovered {
            self.pointer = None;
        }
    }

    pub fn press(&mut self) {
        self.pressed = true;
    }

    pub fn pointer_at(&mut self, at: f64, dragging: bool) {
        self.pointer = Some(at.clamp(0.0, 1.0));
        self.dragging = dragging && self.pressed;
    }

    pub fn release(&mut self) {
        self.pressed = false;
        self.dragging = false;
    }

    /// The frame for a value at `fraction` of the range, in `steps` steps.
    pub fn frame(&mut self, fraction: f64, steps: f64, now: f64, reduced: bool) -> SliderFrame {
        if self.dragging || reduced {
            self.thumb.set(fraction);
        } else {
            self.thumb.animate_to(fraction, now);
        }
        let pointing = self.hovered && !self.pressed && self.pointer.is_some();
        self.preview.animate_to(f64::from(u8::from(pointing)), now);
        let thumb = self.thumb.value(now);
        let preview = self.pointer.map(|at| {
            let steps = steps.max(1.0);
            let snapped = (at * steps).round() / steps;
            let (edge_low, edge_high) = (snapped <= 0.0, snapped >= 1.0);
            if snapped < thumb {
                Span {
                    from: snapped as f32,
                    to: thumb as f32,
                    from_edge: edge_low,
                    to_edge: false,
                }
            } else {
                Span {
                    from: thumb as f32,
                    to: snapped as f32,
                    from_edge: false,
                    to_edge: edge_high,
                }
            }
        });
        self.bubble(self.hovered || self.pressed, now, reduced);
        let bubble = self.bubble.as_ref().map(|bubble| {
            (
                bubble.opacity.value(now).clamp(0.0, 1.0) as f32,
                bubble.y.value(now) as f32,
            )
        });
        let bubble_moving = self
            .bubble
            .as_ref()
            .is_some_and(|bubble| bubble.leaving || !bubble.opacity.is_done(now));
        SliderFrame {
            thumb: thumb as f32,
            preview,
            preview_opacity: self.preview.value(now).clamp(0.0, 1.0) as f32,
            bubble,
            animating: !self.thumb.is_done(now) || !self.preview.is_done(now) || bubble_moving,
        }
    }

    /// `{ opacity 0, y 4 }` → `{ 1, 0 }` on springs.fast; leaves to `{ 0, 4 }` in 0.1 s.
    fn bubble(&mut self, show: bool, now: f64, reduced: bool) {
        match &mut self.bubble {
            Some(bubble) if show && !bubble.leaving => {}
            _ if show => {
                self.bubble = Some(Bubble {
                    opacity: Animated::enter(0.0, 1.0, now, Transition::fast()),
                    y: if reduced {
                        Animated::new(0.0, Transition::fast())
                    } else {
                        Animated::enter(4.0, 0.0, now, Transition::fast())
                    },
                    leaving: false,
                });
            }
            Some(bubble) if !bubble.leaving => {
                let out = Transition::duration(0.1);
                bubble.leaving = true;
                bubble.opacity.animate_with(0.0, now, out);
                if reduced {
                    bubble.y.set(4.0);
                } else {
                    bubble.y.animate_with(4.0, now, out);
                }
            }
            Some(bubble) if bubble.opacity.is_done(now) => self.bubble = None,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_springs_and_drag_follows() {
        let mut slider = SliderMotion::new(0.2);
        slider.press();
        assert_eq!(slider.frame(0.8, 55.0, 0.0, false).thumb, 0.2);
        slider.pointer_at(0.9, true);
        assert_eq!(slider.frame(0.9, 55.0, 0.01, false).thumb, 0.9);
    }

    #[test]
    fn bubble_follows_interaction() {
        let mut slider = SliderMotion::new(0.5);
        slider.hover(true);
        slider.pointer_at(0.75, false);
        let frame = slider.frame(0.5, 4.0, 0.0, false);
        let span = frame.preview.expect("preview");
        assert_eq!((span.from, span.to, span.to_edge), (0.5, 0.75, false));
        assert!(frame.bubble.is_some());
        slider.hover(false);
        slider.frame(0.5, 4.0, 0.5, false);
        assert!(slider.frame(0.5, 4.0, 0.7, false).bubble.is_none());
    }
}
