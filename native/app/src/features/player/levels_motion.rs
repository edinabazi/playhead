//! `LevelsPanel.tsx`'s presence: the meter strip opens from height 0 and opacity 0, its negative
//! bottom margin cancelling the player's row gap (`PLAYER_GAP`), on spring 420/40/0.7. Nothing
//! animates on first paint. With Reduce motion the height jumps; opacity and margin still spring.

use playhead_model::levels::METER_HEIGHT;
use playhead_model::motion::{Animated, Transition};

use super::view::PLAYER_GAP;
use crate::widgets::motion;

const CLOSED_MARGIN: f64 = -(PLAYER_GAP as f64);

fn spring() -> Transition {
    Transition::physics(420.0, 40.0, 0.7)
}

pub struct LevelsMotion {
    open: bool,
    /// 0 closed, 1 open.
    height: Animated,
    opacity: Animated,
    margin: Animated,
}

/// The strip's height, opacity and bottom margin this frame.
pub struct LevelsFrame {
    pub height: f32,
    pub opacity: f32,
    pub margin: f32,
    /// Shown at all: open, or still closing.
    pub shown: bool,
    pub animating: bool,
}

impl LevelsMotion {
    pub fn new(open: bool) -> Self {
        let value = f64::from(u8::from(open));
        Self {
            open,
            height: Animated::new(value, spring()),
            opacity: Animated::new(value, spring()),
            margin: Animated::new(if open { 0.0 } else { CLOSED_MARGIN }, spring()),
        }
    }

    pub fn frame(&mut self, open: bool, cx: &gpui_kit::App) -> LevelsFrame {
        let now = motion::now();
        if open != self.open {
            self.open = open;
            let target = f64::from(u8::from(open));
            if motion::reduced(cx) {
                self.height.set(target);
            } else {
                self.height.animate_to(target, now);
            }
            self.opacity.animate_to(target, now);
            self.margin
                .animate_to(if open { 0.0 } else { CLOSED_MARGIN }, now);
        }
        let animating =
            !(self.height.is_done(now) && self.opacity.is_done(now) && self.margin.is_done(now));
        LevelsFrame {
            height: (self.height.value(now).max(0.0) as f32) * METER_HEIGHT,
            opacity: self.opacity.value(now).clamp(0.0, 1.0) as f32,
            margin: self.margin.value(now) as f32,
            shown: open || animating,
            animating,
        }
    }
}
