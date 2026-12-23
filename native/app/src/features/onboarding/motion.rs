//! The onboarding's clock. Every screen animates as a function of the seconds since its step
//! opened, so changing step replays that step's entrance. Under Reduce motion everything is drawn
//! settled and nothing keeps moving.

use gpui_kit::{div, px, Div, IntoElement, ParentElement, Styled};

#[derive(Clone, Copy)]
pub struct Clock {
    /// Seconds since this step opened.
    pub t: f32,
    /// Seconds since onboarding opened, for the parts that keep moving.
    pub live: f32,
    pub reduced: bool,
}

/// By when every step's entrance has finished, the counting numbers of the upgrade's welcome last.
const ENTRANCE: f32 = 3.0;

impl Clock {
    /// Whether the step is still coming in and needs every frame. Onboarding used to ask for
    /// them for as long as it was open. What moves after that asks for itself (`mark::busy`).
    pub fn entering(&self) -> bool {
        !self.reduced && self.t < ENTRANCE
    }

    /// How far along (0 to 1) something is that starts `delay` into the step and takes `length`.
    pub fn at(&self, delay: f32, length: f32) -> f32 {
        if self.reduced {
            return 1.0;
        }
        ((self.t - delay) / length).clamp(0.0, 1.0)
    }

    /// How much the live motion shows: none under Reduce motion.
    pub fn alive(&self) -> f32 {
        if self.reduced {
            0.0
        } else {
            1.0
        }
    }
}

pub fn ease_out(p: f32) -> f32 {
    1.0 - (1.0 - p).powi(3)
}

/// Fades in while rising 16px, starting `delay` into the step.
pub fn rise(clock: Clock, delay: f32, child: impl IntoElement) -> Div {
    let p = ease_out(clock.at(delay, 0.6));
    div()
        .relative()
        .top(px(16.0 * (1.0 - p)))
        .opacity(p)
        .child(child)
}

/// Fades in without moving.
pub fn fade(clock: Clock, delay: f32, child: impl IntoElement) -> Div {
    div().opacity(ease_out(clock.at(delay, 0.5))).child(child)
}
