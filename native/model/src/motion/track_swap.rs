//! What the player's top row does when the track changes (`Player.tsx`): the old cover and the
//! new one crossfade on top of each other (`mode="popLayout"`), while the title block leaves
//! first and the new one comes in after it (`mode="wait"`), its title row and artist line
//! following a little later. Blur is left to the renderer that can draw it.

use super::{Animated, Transition};

/// A layer's opacity, y offset and scale.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    opacity: Animated,
    y: Animated,
    scale: Animated,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub opacity: f32,
    pub y: f32,
    pub scale: f32,
}

/// `{ opacity, y, scale }` from → to, opacity on its own transition. With Reduce motion the
/// y and scale jump to where they end.
struct Leg {
    from: (f64, f64, f64),
    to: (f64, f64, f64),
    moves: Transition,
    fades: Transition,
}

impl Layer {
    fn run(leg: Leg, now: f64, delay: f64, reduced: bool) -> Self {
        if reduced {
            return Self {
                opacity: Animated::new(leg.to.0, leg.fades),
                y: Animated::new(leg.to.1, leg.moves),
                scale: Animated::new(leg.to.2, leg.moves),
            };
        }
        Self {
            opacity: Animated::enter(leg.from.0, leg.to.0, now, leg.fades).with_delay(delay),
            y: Animated::enter(leg.from.1, leg.to.1, now, leg.moves).with_delay(delay),
            scale: Animated::enter(leg.from.2, leg.to.2, now, leg.moves).with_delay(delay),
        }
    }

    pub fn at(&self, now: f64) -> Pose {
        Pose {
            opacity: self.opacity.value(now).clamp(0.0, 1.0) as f32,
            y: self.y.value(now) as f32,
            scale: self.scale.value(now) as f32,
        }
    }

    fn end(&self, start: f64) -> f64 {
        // `is_done` is monotonic; find when all three settle.
        let mut t = start;
        while t < start + 3.0 && !self.is_done(t) {
            t += 1.0 / 240.0;
        }
        t
    }

    fn is_done(&self, now: f64) -> bool {
        self.opacity.is_done(now) && self.y.is_done(now) && self.scale.is_done(now)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackSwap {
    pub art_in: Layer,
    pub art_out: Layer,
    pub title_out: Layer,
    pub title_in: Layer,
    pub row_in: Layer,
    pub artist_in: Layer,
    /// When the old title block is gone and the new one starts.
    pub title_swap_at: f64,
    end: f64,
}

impl TrackSwap {
    pub fn start(now: f64, reduced: bool) -> Self {
        let art = Transition::physics(520.0, 36.0, 0.72);
        let title = Transition::physics(500.0, 36.0, 0.68);
        let art_in = Layer::run(
            Leg {
                from: (0.0, 6.0, 0.92),
                to: (1.0, 0.0, 1.0),
                moves: art,
                fades: Transition::duration(0.16),
            },
            now,
            0.0,
            reduced,
        );
        let art_out = Layer::run(
            Leg {
                from: (1.0, 0.0, 1.0),
                to: (0.0, -4.0, 0.96),
                moves: art,
                fades: Transition::duration(0.16),
            },
            now,
            0.0,
            reduced,
        );
        let title_out = Layer::run(
            Leg {
                from: (1.0, 0.0, 1.0),
                to: (0.0, -5.0, 1.0),
                moves: title,
                fades: Transition::duration(0.15),
            },
            now,
            0.0,
            reduced,
        );
        // The exit's filter runs 0.2 s, so the block waits at least that long (instant under Reduce motion).
        let title_swap_at = if reduced {
            now
        } else {
            title_out.end(now).max(now + 0.2)
        };
        let wait = title_swap_at - now;
        let enter = |from_y: f64, moves: Transition, fades: Transition, delay: f64| {
            Layer::run(
                Leg {
                    from: (0.0, from_y, 1.0),
                    to: (1.0, 0.0, 1.0),
                    moves,
                    fades,
                },
                now,
                wait + delay,
                reduced,
            )
        };
        let title_in = enter(7.0, title, Transition::duration(0.15), 0.0);
        let row_in = enter(
            5.0,
            Transition::duration(0.16),
            Transition::duration(0.16),
            0.03,
        );
        let artist_in = enter(
            5.0,
            Transition::duration(0.16),
            Transition::duration(0.16),
            0.07,
        );
        let end = [&art_in, &art_out, &title_in, &row_in, &artist_in]
            .iter()
            .map(|layer| layer.end(now))
            .fold(title_swap_at, f64::max);
        Self {
            art_in,
            art_out,
            title_out,
            title_in,
            row_in,
            artist_in,
            title_swap_at,
            end,
        }
    }

    pub fn is_done(&self, now: f64) -> bool {
        now >= self.end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_waits_for_the_exit() {
        let swap = TrackSwap::start(10.0, false);
        assert!(swap.title_swap_at >= 10.2);
        let before = swap.title_in.at(swap.title_swap_at - 0.01);
        assert_eq!(before.opacity, 0.0);
        assert_eq!(before.y, 7.0);
        assert_eq!(swap.art_in.at(10.0).scale, 0.92);
        assert!(swap.is_done(13.5));
        let settled = swap.art_in.at(13.5);
        assert_eq!((settled.opacity, settled.y, settled.scale), (1.0, 0.0, 1.0));
    }

    #[test]
    fn reduced_motion_swaps_instantly() {
        let swap = TrackSwap::start(10.0, true);
        assert_eq!(swap.art_in.at(10.0), Pose { opacity: 1.0, y: 0.0, scale: 1.0 });
        assert_eq!(swap.title_in.at(10.0), Pose { opacity: 1.0, y: 0.0, scale: 1.0 });
        assert_eq!(swap.artist_in.at(10.0), Pose { opacity: 1.0, y: 0.0, scale: 1.0 });
        assert_eq!(swap.title_swap_at, 10.0);
        assert!(swap.is_done(10.0));
    }
}
