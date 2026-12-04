//! Framer Motion in GPUI. Transitions come from `playhead_model::motion`, which resolves springs
//! and eases the way Framer does; this turns them into GPUI animations (for elements that enter
//! with `with_animation`) and gives retargetable values (`Animated`) a shared clock.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gpui_kit::Animation;
use playhead_model::motion::Transition;

/// Seconds since the app started: the clock every `Animated` value runs on.
pub fn now() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// A GPUI animation that follows `transition` from 0 to 1 (springs may overshoot).
pub fn animation(transition: Transition) -> Animation {
    let length = transition.length(0.0);
    Animation::new(Duration::from_secs_f64(length.max(0.001)))
        .with_easing(move |t| transition.progress(f64::from(t) * length, 0.0) as f32)
}

/// The app's Reduce motion setting. Framer's `MotionConfig reducedMotion="always"` makes
/// positions, sizes and transforms instant while opacity and colour still animate.
#[derive(Default)]
struct ReduceMotion(bool);

impl gpui_kit::Global for ReduceMotion {}

pub fn set_reduced(reduced: bool, cx: &mut gpui_kit::App) {
    cx.set_global(ReduceMotion(reduced));
}

pub fn reduced(cx: &gpui_kit::App) -> bool {
    cx.try_global::<ReduceMotion>()
        .is_some_and(|reduce| reduce.0)
}

/// One property's motion in [`together`]: its transition, how late it starts (Framer's `delay`
/// and `delayChildren`), and whether it moves something (instant under Reduce motion).
#[derive(Clone, Copy, Debug)]
pub struct Track {
    transition: Transition,
    delay: f64,
    movement: bool,
}

impl Track {
    /// A colour or opacity change, which still animates under Reduce motion.
    pub fn fade(transition: Transition) -> Self {
        Self {
            transition,
            delay: 0.0,
            movement: false,
        }
    }

    /// A position, size or transform change: instant under Reduce motion.
    pub fn movement(transition: Transition) -> Self {
        Self {
            movement: true,
            ..Self::fade(transition)
        }
    }

    pub fn delayed(self, delay: f64) -> Self {
        Self { delay, ..self }
    }

    fn length(&self, reduced: bool) -> f64 {
        if reduced && self.movement {
            0.0
        } else {
            self.delay + self.transition.length(0.0)
        }
    }

    fn progress(&self, elapsed: f64, reduced: bool) -> f32 {
        if reduced && self.movement {
            return 1.0;
        }
        let elapsed = elapsed - self.delay;
        if elapsed <= 0.0 {
            0.0
        } else {
            self.transition.progress(elapsed, 0.0) as f32
        }
    }
}

/// Animates several properties at once, each on its own track, as Framer runs one transition
/// per property side by side. `animator` is called once per track with that track's progress.
/// (GPUI's `with_animations` chains its animations one after another instead, which would slide
/// a panel in fully opaque and only then fade it in.)
pub fn together<E>(
    element: E,
    id: impl Into<gpui_kit::ElementId>,
    tracks: Vec<Track>,
    cx: &gpui_kit::App,
    animator: impl Fn(E, usize, f32) -> E + 'static,
) -> gpui_kit::AnimationElement<E>
where
    E: gpui_kit::IntoElement + 'static,
{
    use gpui_kit::AnimationExt;
    let reduced = reduced(cx);
    let length = tracks
        .iter()
        .map(|track| track.length(reduced))
        .fold(0.001, f64::max);
    element.with_animation(
        id,
        Animation::new(Duration::from_secs_f64(length)),
        move |element, t| {
            let elapsed = f64::from(t) * length;
            tracks
                .iter()
                .enumerate()
                .fold(element, |element, (index, track)| {
                    animator(element, index, track.progress(elapsed, reduced))
                })
        },
    )
}

/// `from` blended toward `to` in RGB, as CSS and Framer interpolate colours.
pub fn mix(from: gpui_kit::Hsla, to: gpui_kit::Hsla, amount: f32) -> gpui_kit::Hsla {
    let (a, b) = (from.to_rgb(), to.to_rgb());
    let t = amount.clamp(0.0, 1.0);
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    gpui_kit::Rgba {
        r: lerp(a.r, b.r),
        g: lerp(a.g, b.g),
        b: lerp(a.b, b.b),
        a: lerp(a.a, b.a),
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_run_side_by_side() {
        let rise = Track::movement(Transition::physics(520.0, 38.0, 0.78));
        let fade = Track::fade(Transition::duration(0.14));
        // Both have started 50 ms in: neither waits for the other to finish.
        assert!(rise.progress(0.05, false) > 0.1);
        assert!(fade.progress(0.05, false) > 0.1);
        assert!((fade.progress(0.14, false) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn delays_and_reduce_motion() {
        let fade = Track::fade(Transition::duration(0.14)).delayed(0.1);
        assert_eq!(fade.progress(0.05, false), 0.0);
        assert!(fade.progress(0.15, false) > 0.0);
        let rise = Track::movement(Transition::duration(0.3));
        assert_eq!(rise.progress(0.0, true), 1.0);
        assert_eq!(rise.length(true), 0.0);
        assert_eq!(fade.progress(0.05, true), 0.0);
    }
}
