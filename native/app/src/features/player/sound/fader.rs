//! The tempo fader: the rate ↔ percent ↔ pointer maths (with a magnetic 0% detent) and its
//! painting, a CDJ-style pitch fader on a groove with ticks.

use gpui_kit::{fill, point, px, size, Bounds, Pixels, Window};

use super::tempo::TempoRange;
use crate::theme;

pub(super) const FADER_HEIGHT: f32 = 32.0;
pub(super) const FADER_INSET_X: f32 = 9.0;
const THUMB_W: f32 = 14.0;
const THUMB_H: f32 = 22.0;
const RAIL_H: f32 = 4.0;
/// Magnetic center detent zone as a fraction of half-travel so 0.0% is effortless to hit.
const CENTER_DETENT_FRAC: f64 = 0.035;

/// Converts a playback rate (e.g. `1.032`) to a percent offset (`+3.2`).
pub(super) fn rate_to_percent(rate: f64) -> f64 {
    ((rate - 1.0) * 100.0 * 10.0).round() / 10.0
}

/// Converts a percent offset (`-50.0..=50.0`) into a playback rate (`0.5..=1.5`).
pub(super) fn percent_to_rate(percent: f64, range: TempoRange) -> f64 {
    let max = range.max_percent();
    let clamped = (percent.clamp(-max, max) * 10.0).round() / 10.0;
    (1.0 + clamped / 100.0).clamp(0.5, 2.0)
}

/// Converts an x-coordinate over `bounds` into a playback rate with magnetic 0.0% center detent.
pub(super) fn rate_at_x(bounds: Bounds<Pixels>, x: Pixels, range: TempoRange) -> f64 {
    let width = f32::from(bounds.size.width);
    let travel = (width - 2.0 * FADER_INSET_X).max(1.0);
    let rel = ((f32::from(x - bounds.origin.x) - FADER_INSET_X) / travel).clamp(0.0, 1.0) as f64;
    let signed = rel * 2.0 - 1.0; // -1.0 .. +1.0
    if signed.abs() < CENTER_DETENT_FRAC {
        return 1.0;
    }
    let max = range.max_percent();
    let step = if max <= 16.0 { 0.1 } else { 0.5 };
    let pct = ((signed * max) / step).round() * step;
    percent_to_rate(pct, range)
}

/// Semitone pitch shift when Master Tempo is off (`12 * log2(rate)`).
pub(super) fn rate_to_semitones(rate: f64) -> f64 {
    if rate <= 0.0 || !rate.is_finite() {
        return 0.0;
    }
    12.0 * rate.log2()
}

pub(super) fn paint_fader(
    bounds: Bounds<Pixels>,
    rate: f64,
    range: TempoRange,
    window: &mut Window,
) {
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    if width <= 2.0 * FADER_INSET_X {
        return;
    }
    let origin = bounds.origin;
    let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));
    let travel = width - 2.0 * FADER_INSET_X;
    let center_x = FADER_INSET_X + travel * 0.5;
    let center_y = height * 0.5;

    // Ticks at the ends, the quarters and a taller one at 0%.
    for frac in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
        let tx = FADER_INSET_X + frac * travel;
        let is_center = (frac - 0.5).abs() < 0.01;
        let tick_h = if is_center { 16.0 } else { 8.0 };
        window.paint_quad(fill(
            Bounds::new(
                at(tx - 0.5, center_y - tick_h * 0.5),
                size(px(1.0), px(tick_h)),
            ),
            if is_center {
                theme::line_strong()
            } else {
                theme::hairline()
            },
        ));
    }

    let mut rail = fill(
        Bounds::new(
            at(FADER_INSET_X, center_y - RAIL_H * 0.5),
            size(px(travel), px(RAIL_H)),
        ),
        theme::wash(),
    );
    rail.corner_radii = gpui_kit::Corners::all(px(RAIL_H / 2.0));
    window.paint_quad(rail);

    let max_pct = range.max_percent();
    let pct = ((rate - 1.0) * 100.0).clamp(-max_pct, max_pct);
    let norm = ((pct / max_pct) * 0.5 + 0.5) as f32;
    let thumb_x = FADER_INSET_X + norm * travel;
    let pitched = pct.abs() >= 0.05;

    // The stretch from 0% to the cap, in the accent.
    if pitched {
        let left = thumb_x.min(center_x);
        let mut active = fill(
            Bounds::new(
                at(left, center_y - RAIL_H * 0.5),
                size(px((thumb_x - center_x).abs()), px(RAIL_H)),
            ),
            theme::brand(),
        );
        active.corner_radii = gpui_kit::Corners::all(px(RAIL_H / 2.0));
        window.paint_quad(active);
    }

    // The cap, with a notch down its middle.
    let mut cap = fill(
        Bounds::new(
            at(thumb_x - THUMB_W * 0.5, center_y - THUMB_H * 0.5),
            size(px(THUMB_W), px(THUMB_H)),
        ),
        if pitched {
            theme::brand()
        } else {
            theme::ink()
        },
    );
    cap.corner_radii = gpui_kit::Corners::all(px(4.0));
    window.paint_quad(cap);
    window.paint_quad(fill(
        Bounds::new(at(thumb_x - 0.5, center_y - 5.0), size(px(1.0), px(10.0))),
        if pitched {
            theme::on_brand()
        } else {
            theme::on_ink()
        },
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dj_tempo_math_and_center_detent_snap() {
        assert_eq!(rate_to_percent(1.0), 0.0);
        assert_eq!(rate_to_percent(1.06), 6.0);
        assert_eq!(rate_to_percent(0.92), -8.0);
        assert!((percent_to_rate(3.2, TempoRange::Eight) - 1.032).abs() < 1e-9);
        assert!((percent_to_rate(12.0, TempoRange::Eight) - 1.08).abs() < 1e-9);
        assert!((rate_to_semitones(2.0) - 12.0).abs() < 1e-9);
        assert!((rate_to_semitones(0.5) + 12.0).abs() < 1e-9);

        let w = 200.0 + 2.0 * FADER_INSET_X;
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(w), px(30.0)));
        // Dead-center and slightly off-center snap cleanly to 1.000
        assert_eq!(rate_at_x(bounds, px(w / 2.0), TempoRange::Eight), 1.0);
        assert_eq!(rate_at_x(bounds, px(w / 2.0 + 2.0), TempoRange::Eight), 1.0);
        // Far left / right hit exact ±8%
        assert!((rate_at_x(bounds, px(FADER_INSET_X), TempoRange::Eight) - 0.92).abs() < 1e-9);
        assert!((rate_at_x(bounds, px(w - FADER_INSET_X), TempoRange::Eight) - 1.08).abs() < 1e-9);
    }
}
