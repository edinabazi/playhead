//! Interactive Parametric EQ frequency response curve (`20 Hz – 20 kHz`, `±12 dB`) with
//! draggable band nodes and hit-testing.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    canvas, div, fill, point, prelude::*, px, size, Bounds, Hsla, ParentElement, PathBuilder,
    Pixels, Point, Styled, Window,
};
use playhead_core::dsp::ParametricBand;
use playhead_model::audio::equalizer::{self, GAIN_LIMIT_DB, MAX_FREQ_HZ, MIN_FREQ_HZ};
use playhead_model::settings::EqualizerSettings;

use crate::theme;

pub const CURVE_HEIGHT: f32 = 112.0;
const DECADES: f64 = 3.0; // log10(20000 / 20) = 3.0
const CURVE_POINTS: usize = 161;
const CURVE_STROKE: f32 = 2.0;
const CURVE_FILL_ALPHA: f32 = 0.08;
const CURVE_PAD_Y: f32 = 10.0;
const NODE_RADIUS: f32 = 5.0;
const SELECTED_RING_RADIUS: f32 = 8.5;
const HIT_RADIUS: f32 = 14.0;
const LABEL_SIZE: f32 = 10.0;
const MARK_BOTTOM: f32 = 3.0;
const MARK_INSET: f32 = 4.0;

pub fn format_gain(gain_db: f64) -> String {
    let rounded = (gain_db * 10.0).round() / 10.0;
    if rounded.abs() < 0.05 {
        "0.0 dB".into()
    } else if rounded > 0.0 {
        format!("+{rounded:.1} dB")
    } else {
        format!("{rounded:.1} dB")
    }
}

pub fn freq_to_x(frequency: f64, width: f32) -> f32 {
    let clamped = frequency.clamp(MIN_FREQ_HZ, MAX_FREQ_HZ);
    ((clamped / MIN_FREQ_HZ).log10() / DECADES) as f32 * width
}

pub fn gain_to_y(gain_db: f64, height: f32) -> f32 {
    let clamped = gain_db.clamp(-GAIN_LIMIT_DB, GAIN_LIMIT_DB);
    let mid = height / 2.0;
    let span = (mid - CURVE_PAD_Y).max(1.0);
    mid - (clamped / GAIN_LIMIT_DB) as f32 * span
}

/// Converts a pointer position over the curve canvas into `(frequency_hz, gain_db)`.
pub fn freq_gain_at(bounds: Bounds<Pixels>, pos: Point<Pixels>) -> (f64, f64) {
    let width = f32::from(bounds.size.width).max(1.0);
    let height = f32::from(bounds.size.height).max(1.0);
    let rx = (f32::from(pos.x - bounds.origin.x) / width).clamp(0.0, 1.0) as f64;
    let freq = equalizer::clamp_frequency(MIN_FREQ_HZ * 10f64.powf(rx * DECADES));
    let mid = height / 2.0;
    let span = (mid - CURVE_PAD_Y).max(1.0);
    let ry = (mid - f32::from(pos.y - bounds.origin.y)) / span;
    let gain = equalizer::clamp_gain(ry as f64 * GAIN_LIMIT_DB);
    (freq, gain)
}

/// Finds the closest parametric band node within `HIT_RADIUS` pixels of `pos`.
pub fn hit_test_band(
    bounds: Bounds<Pixels>,
    bands: &[ParametricBand],
    pos: Point<Pixels>,
) -> Option<usize> {
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let lx = f32::from(pos.x - bounds.origin.x);
    let ly = f32::from(pos.y - bounds.origin.y);
    let mut best: Option<(usize, f32)> = None;
    for (index, band) in bands.iter().enumerate() {
        let bx = freq_to_x(band.frequency, width);
        let by = gain_to_y(if band.filter_type.uses_gain() { band.gain_db } else { 0.0 }, height);
        let dist = ((lx - bx).powi(2) + (ly - by).powi(2)).sqrt();
        if dist <= HIT_RADIUS && best.is_none_or(|(_, d)| dist < d) {
            best = Some((index, dist));
        }
    }
    best.map(|(i, _)| i)
}

fn paint_curve(
    bounds: Bounds<Pixels>,
    settings: &EqualizerSettings,
    bands: &[ParametricBand],
    selected: usize,
    window: &mut Window,
) {
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let origin = bounds.origin;
    let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));

    // Vertical frequency guides (100 Hz, 1 kHz, 10 kHz)
    for frequency in [100.0, 1000.0, 10_000.0] {
        window.paint_quad(fill(
            Bounds::new(at(freq_to_x(frequency, width), 0.0), size(px(1.0), px(height))),
            theme::hairline(),
        ));
    }
    // Horizontal ±6 dB subtle guides + 0 dB axis
    for db in [-6.0, 6.0] {
        window.paint_quad(fill(
            Bounds::new(at(0.0, gain_to_y(db, height)), size(px(width), px(1.0))),
            theme::alpha(theme::hairline(), 0.55),
        ));
    }
    let zero_y = gain_to_y(0.0, height);
    window.paint_quad(fill(
        Bounds::new(at(0.0, zero_y), size(px(width), px(1.0))),
        theme::line_strong(),
    ));

    // Composite frequency response curve (shown even if EQ disabled, tinted muted)
    let mut eval_settings = settings.clone();
    eval_settings.enabled = true;
    eval_settings.bands = bands.to_vec();
    let points: Vec<(f32, f32)> = (0..CURVE_POINTS)
        .map(|index| {
            let frequency =
                MIN_FREQ_HZ * 10f64.powf(index as f64 / (CURVE_POINTS - 1) as f64 * DECADES);
            let gain = equalizer::response_db(&eval_settings, frequency)
                .clamp(-GAIN_LIMIT_DB, GAIN_LIMIT_DB);
            (freq_to_x(frequency, width), gain_to_y(gain, height))
        })
        .collect();

    let color: Hsla = if settings.enabled {
        theme::ink()
    } else {
        theme::muted()
    };
    let mut area = PathBuilder::fill();
    area.move_to(at(0.0, zero_y));
    for &(px_, py) in &points {
        area.line_to(at(px_, py));
    }
    area.line_to(at(width, zero_y));
    area.close();
    if let Ok(path) = area.build() {
        window.paint_path(path, theme::alpha(color, CURVE_FILL_ALPHA));
    }
    let mut line = PathBuilder::stroke(px(CURVE_STROKE));
    for (index, &(px_, py)) in points.iter().enumerate() {
        if index == 0 {
            line.move_to(at(px_, py));
        } else {
            line.line_to(at(px_, py));
        }
    }
    if let Ok(path) = line.build() {
        window.paint_path(path, color);
    }

    // Draggable control nodes for each parametric band
    for (index, band) in bands.iter().enumerate() {
        let bx = freq_to_x(band.frequency, width);
        let by = gain_to_y(
            if band.filter_type.uses_gain() {
                band.gain_db
            } else {
                0.0
            },
            height,
        );
        let is_selected = index == selected;
        if is_selected {
            let r = SELECTED_RING_RADIUS;
            let ring_color = if settings.enabled && band.enabled {
                theme::alpha(theme::brand(), 0.25)
            } else {
                theme::alpha(theme::muted(), 0.22)
            };
            let mut ring = fill(
                Bounds::new(at(bx - r, by - r), size(px(r * 2.0), px(r * 2.0))),
                ring_color,
            );
            ring.corner_radii = gpui_kit::Corners::all(px(r));
            window.paint_quad(ring);
        }
        let r = if is_selected { NODE_RADIUS + 0.5 } else { NODE_RADIUS };
        // `muted`, not `faint`: on the docked Sound card's tint `faint` all but vanishes, and
        // the dots read as gaps in the line.
        let fill_color = if !settings.enabled || !band.enabled {
            theme::muted()
        } else if is_selected {
            theme::brand()
        } else {
            theme::ink()
        };
        let mut dot = fill(
            Bounds::new(at(bx - r, by - r), size(px(r * 2.0), px(r * 2.0))),
            fill_color,
        );
        dot.corner_radii = gpui_kit::Corners::all(px(r));
        window.paint_quad(dot);
    }
}

/// Interactive parametric response curve with draggable nodes and 100 / 1k / 10k axis labels.
pub fn curve(
    settings: EqualizerSettings,
    bands: Vec<ParametricBand>,
    selected: usize,
    bounds_out: Rc<Cell<Bounds<Pixels>>>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let mark = |label: &'static str, frequency: f64| {
        div()
            .absolute()
            .bottom(px(MARK_BOTTOM))
            .left(gpui_kit::relative(
                ((frequency / MIN_FREQ_HZ).log10() / DECADES) as f32,
            ))
            .ml(px(MARK_INSET))
            .text_size(px(LABEL_SIZE))
            .line_height(px(LABEL_SIZE))
            .font_family(theme::mono_family())
            .font_weight(gpui_kit::FontWeight::MEDIUM)
            .text_color(theme::muted())
            .child(label)
    };
    div()
        .id("parametric-eq-curve")
        .relative()
        .w_full()
        .h(px(CURVE_HEIGHT))
        .rounded(px(theme::RADIUS_SM))
        .bg(theme::hover_tint())
        .cursor_crosshair()
        .child(
            canvas(
                move |bounds, _, _| bounds_out.set(bounds),
                move |bounds, _, window, _| paint_curve(bounds, &settings, &bands, selected, window),
            )
            .size_full(),
        )
        .child(mark("100", 100.0))
        .child(mark("1k", 1000.0))
        .child(mark("10k", 10_000.0))
}
