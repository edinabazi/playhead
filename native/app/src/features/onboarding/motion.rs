//! The onboarding's clock. Every screen animates as a function of the seconds since its step
//! opened, so changing step replays that step's entrance, and the strip's playhead glides from
//! wherever it was. Under Reduce motion everything is drawn settled and nothing keeps moving.

use gpui_kit::{div, px, Div, IntoElement, ParentElement, Styled};

#[derive(Clone, Copy)]
pub struct Clock {
    /// Seconds since this step opened.
    pub t: f32,
    /// Seconds since onboarding opened, for the parts that keep moving.
    pub live: f32,
    pub reduced: bool,
}

impl Clock {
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

pub fn ease_in_out(p: f32) -> f32 {
    if p < 0.5 {
        4.0 * p * p * p
    } else {
        1.0 - (-2.0 * p + 2.0).powi(3) / 2.0
    }
}

/// Runs a little past the end before settling, like a spring.
pub fn ease_back(p: f32) -> f32 {
    let (c1, c3) = (1.5, 2.5);
    1.0 + c3 * (p - 1.0).powi(3) + c1 * (p - 1.0).powi(2)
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
