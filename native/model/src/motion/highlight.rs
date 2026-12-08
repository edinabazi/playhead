//! The shared hover highlight in `Dropdown` (and the other proximity-hover lists): one rounded
//! fill that springs from item to item with `springs.fast`, fades in over 80 ms when the pointer
//! arrives and out over 60 ms when it leaves. A new arrival starts a new highlight at the item
//! while the old one finishes fading, as `AnimatePresence` keyed by the hover session does.

use super::{Animated, CubicBezier, Transition};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug)]
struct Glow {
    left: Animated,
    top: Animated,
    width: Animated,
    height: Animated,
    opacity: Animated,
}

impl Glow {
    fn at(rect: Rect, now: f64) -> Self {
        let spring = Transition::fast();
        Self {
            left: Animated::new(rect.left, spring),
            top: Animated::new(rect.top, spring),
            width: Animated::new(rect.width, spring),
            height: Animated::new(rect.height, spring),
            opacity: Animated::enter(0.0, 1.0, now, fade_in()),
        }
    }

    fn settled(rect: Rect) -> Self {
        let spring = Transition::fast();
        Self {
            left: Animated::new(rect.left, spring),
            top: Animated::new(rect.top, spring),
            width: Animated::new(rect.width, spring),
            height: Animated::new(rect.height, spring),
            opacity: Animated::new(1.0, fade_in()),
        }
    }

    fn rect(&self, now: f64) -> Rect {
        Rect {
            left: self.left.value(now),
            top: self.top.value(now),
            width: self.width.value(now),
            height: self.height.value(now),
        }
    }

    fn is_done(&self, now: f64) -> bool {
        [
            &self.left,
            &self.top,
            &self.width,
            &self.height,
            &self.opacity,
        ]
        .iter()
        .all(|value| value.is_done(now))
    }
}

/// `opacity: { duration: 0.08 }`; Framer runs opacity on WAAPI, whose default ease is easeOut.
fn fade_in() -> Transition {
    Transition::tween(0.08, CubicBezier::EASE_OUT)
}

/// `exit: { opacity: 0, transition: { duration: 0.06 } }`.
fn fade_out() -> Transition {
    Transition::tween(0.06, CubicBezier::EASE_OUT)
}

#[derive(Clone, Debug, Default)]
pub struct Highlight {
    current: Option<Glow>,
    leaving: Vec<Glow>,
}

impl Highlight {
    /// The pointer or focus is on the item at `rect`.
    pub fn show(&mut self, rect: Rect, now: f64) {
        match &mut self.current {
            Some(glow) => {
                glow.left.animate_to(rect.left, now);
                glow.top.animate_to(rect.top, now);
                glow.width.animate_to(rect.width, now);
                glow.height.animate_to(rect.height, now);
            }
            None => self.current = Some(Glow::at(rect, now)),
        }
    }

    /// The pointer left: the highlight fades where it is.
    pub fn hide(&mut self, now: f64) {
        if let Some(mut glow) = self.current.take() {
            glow.opacity.animate_with(0.0, now, fade_out());
            self.leaving.push(glow);
        }
    }

    /// Jumps straight to `rect` without fading or gliding (Reduce motion).
    pub fn snap(&mut self, rect: Rect) {
        self.leaving.clear();
        self.current = Some(Glow::settled(rect));
    }

    /// Clears the highlight immediately without fading out (Reduce motion).
    pub fn clear(&mut self) {
        self.current = None;
        self.leaving.clear();
    }

    pub fn is_shown(&self) -> bool {
        self.current.is_some()
    }

    /// Every fill to draw, oldest first, with its opacity. Drops finished fades.
    pub fn frames(&mut self, now: f64) -> Vec<(Rect, f64)> {
        self.leaving.retain(|glow| !glow.is_done(now));
        self.leaving
            .iter()
            .chain(self.current.iter())
            .map(|glow| (glow.rect(now), glow.opacity.value(now)))
            .collect()
    }

    pub fn is_animating(&self, now: f64) -> bool {
        !self.leaving.is_empty() || self.current.as_ref().is_some_and(|glow| !glow.is_done(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(top: f64) -> Rect {
        Rect {
            left: 4.0,
            top,
            width: 216.0,
            height: 35.5,
        }
    }

    #[test]
    fn fades_in_then_springs_between_items() {
        let mut highlight = Highlight::default();
        highlight.show(row(4.0), 0.0);
        let first = highlight.frames(0.0);
        assert_eq!(first, vec![(row(4.0), 0.0)]);
        assert_eq!(highlight.frames(0.08)[0].1, 1.0);
        highlight.show(row(41.5), 1.0);
        let (rect, opacity) = highlight.frames(1.04)[0];
        assert!(rect.top > 4.0 && rect.top < 41.5);
        assert_eq!(opacity, 1.0);
        assert_eq!(highlight.frames(1.08)[0].0, row(41.5));
        assert!(!highlight.is_animating(1.08));
    }

    #[test]
    fn leaving_fades_while_a_new_arrival_starts_fresh() {
        let mut highlight = Highlight::default();
        highlight.show(row(4.0), 0.0);
        highlight.hide(1.0);
        highlight.show(row(80.0), 1.02);
        let frames = highlight.frames(1.03);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].0, row(4.0));
        assert!(frames[0].1 > 0.0 && frames[0].1 < 1.0);
        assert_eq!(frames[1].0, row(80.0));
        assert_eq!(highlight.frames(1.2).len(), 1);
    }

    #[test]
    fn snap_and_clear_are_instant() {
        let mut highlight = Highlight::default();
        highlight.snap(row(4.0));
        assert_eq!(highlight.frames(0.0), vec![(row(4.0), 1.0)]);
        assert!(!highlight.is_animating(0.0));
        highlight.snap(row(41.5));
        assert_eq!(highlight.frames(0.0), vec![(row(41.5), 1.0)]);
        assert!(!highlight.is_animating(0.0));
        highlight.clear();
        assert!(highlight.frames(0.0).is_empty());
        assert!(!highlight.is_animating(0.0));
    }
}
