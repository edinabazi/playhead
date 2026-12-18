//! The Sound card's equalizer curve (`20 Hz – 20 kHz`, `±12 dB`): a labelled grid, the summed
//! response, the selected band's own shape shaded under it, and a node per band to drag.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    canvas, div, fill, point, prelude::*, px, relative, size, Bounds, FontWeight, Hsla,
    ParentElement, PathBuilder, Pixels, Point, Styled, Window,
};
use playhead_core::dsp::{FilterType, ParametricBand};
use playhead_model::audio::equalizer::{self, GAIN_LIMIT_DB, MAX_FREQ_HZ, MIN_FREQ_HZ};
use playhead_model::settings::EqualizerSettings;

use crate::theme;

pub const CURVE_HEIGHT: f32 = 148.0;
const DECADES: f64 = 3.0; // log10(20000 / 20) = 3.0
const CURVE_POINTS: usize = 161;
const CURVE_STROKE: f32 = 1.75;
const CURVE_FILL_ALPHA: f32 = 0.06;
const BAND_FILL_ALPHA: f32 = 0.18;
const CURVE_PAD_Y: f32 = 14.0;
const NODE_RADIUS: f32 = 5.0;
const SELECTED_RING_RADIUS: f32 = 10.0;
const HIT_RADIUS: f32 = 14.0;
const LABEL_SIZE: f32 = 9.5;
const LABEL_INSET: f32 = 5.0;
/// The readout over a dragged node: its width, and its gap above the node.
const READOUT_WIDTH: f32 = 112.0;
const READOUT_GAP: f32 = 26.0;
/// Labelled frequency lines, and the quieter ones between them.
const MAJOR_HZ: [(f64, &str); 3] = [(100.0, "100"), (1000.0, "1k"), (10_000.0, "10k")];
const MINOR_HZ: [f64; 5] = [50.0, 200.0, 500.0, 2000.0, 5000.0];

pub fn format_gain(gain_db: f64) -> String {
    let rounded = (gain_db * 10.0).round() / 10.0;
    if rounded.abs() < 0.05 {
        "0.0 dB".into()
    } else if rounded > 0.0 {
        format!("+{rounded:.1} dB")
    } else {
        format!("−{:.1} dB", rounded.abs())
    }
}

/// `80 Hz`, `250 Hz`, `1.2 kHz`, `10 kHz`.
pub fn format_frequency(hz: f64) -> String {
    if hz >= 1000.0 {
        let khz = hz / 1000.0;
        if khz >= 10.0 || (khz - khz.round()).abs() < 0.05 {
            format!("{} kHz", khz.round() as u32)
        } else {
            format!("{khz:.1} kHz")
        }
    } else {
        format!("{} Hz", hz.round() as u32)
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

/// Where a band's node sits: its frequency, and its gain if its filter has one.
/// How far up the node sits: on the curve, so a shelf's is at half its gain (where the curve
/// passes its corner frequency) and a pass filter's is at 0 dB.
fn node_gain(band: &ParametricBand) -> f64 {
    match band.filter_type {
        FilterType::LowShelf | FilterType::HighShelf => band.gain_db / 2.0,
        filter if filter.uses_gain() => band.gain_db,
        _ => 0.0,
    }
}

/// The gain that puts a dragged node at `pointer_db`: the inverse of `node_gain`.
pub fn gain_for_node(filter: FilterType, pointer_db: f64) -> f64 {
    match filter {
        FilterType::LowShelf | FilterType::HighShelf => {
            (pointer_db * 2.0).clamp(-GAIN_LIMIT_DB, GAIN_LIMIT_DB)
        }
        _ => pointer_db,
    }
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
        let by = gain_to_y(node_gain(band), height);
        let dist = ((lx - bx).powi(2) + (ly - by).powi(2)).sqrt();
        if dist <= HIT_RADIUS && best.is_none_or(|(_, d)| dist < d) {
            best = Some((index, dist));
        }
    }
    best.map(|(i, _)| i)
}

/// The loudest point of the curve, preamp included: above 0 dB the output can clip.
pub fn peak_db(settings: &EqualizerSettings) -> f64 {
    let mut on = settings.clone();
    on.enabled = true;
    (0..CURVE_POINTS)
        .map(|index| {
            let frequency =
                MIN_FREQ_HZ * 10f64.powf(index as f64 / (CURVE_POINTS - 1) as f64 * DECADES);
            equalizer::response_db(&on, frequency)
        })
        .fold(f64::MIN, f64::max)
}

/// The response of `settings` sampled across the curve's width.
fn response_points(settings: &EqualizerSettings, width: f32, height: f32) -> Vec<(f32, f32)> {
    (0..CURVE_POINTS)
        .map(|index| {
            let frequency =
                MIN_FREQ_HZ * 10f64.powf(index as f64 / (CURVE_POINTS - 1) as f64 * DECADES);
            let gain = equalizer::response_db(settings, frequency);
            (freq_to_x(frequency, width), gain_to_y(gain, height))
        })
        .collect()
}

fn paint_area(
    points: &[(f32, f32)],
    zero_y: f32,
    origin: Point<Pixels>,
    color: Hsla,
    window: &mut Window,
) {
    let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));
    let Some(&(first_x, _)) = points.first() else {
        return;
    };
    let last_x = points.last().map_or(first_x, |p| p.0);
    let mut area = PathBuilder::fill();
    area.move_to(at(first_x, zero_y));
    for &(x, y) in points {
        area.line_to(at(x, y));
    }
    area.line_to(at(last_x, zero_y));
    area.close();
    if let Ok(path) = area.build() {
        window.paint_path(path, color);
    }
}

fn paint_dot(
    center: (f32, f32),
    radius: f32,
    origin: Point<Pixels>,
    color: Hsla,
    window: &mut Window,
) {
    let mut dot = fill(
        Bounds::new(
            point(
                origin.x + px(center.0 - radius),
                origin.y + px(center.1 - radius),
            ),
            size(px(radius * 2.0), px(radius * 2.0)),
        ),
        color,
    );
    dot.corner_radii = gpui_kit::Corners::all(px(radius));
    window.paint_quad(dot);
}

fn paint_grid(width: f32, height: f32, origin: Point<Pixels>, window: &mut Window) {
    let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));
    for frequency in MINOR_HZ {
        window.paint_quad(fill(
            Bounds::new(
                at(freq_to_x(frequency, width), 0.0),
                size(px(1.0), px(height)),
            ),
            theme::alpha(theme::hairline(), 0.7),
        ));
    }
    for (frequency, _) in MAJOR_HZ {
        window.paint_quad(fill(
            Bounds::new(
                at(freq_to_x(frequency, width), 0.0),
                size(px(1.0), px(height)),
            ),
            theme::hairline(),
        ));
    }
    for db in [-6.0, 6.0] {
        window.paint_quad(fill(
            Bounds::new(at(0.0, gain_to_y(db, height)), size(px(width), px(1.0))),
            theme::alpha(theme::hairline(), 0.6),
        ));
    }
    window.paint_quad(fill(
        Bounds::new(at(0.0, gain_to_y(0.0, height)), size(px(width), px(1.0))),
        theme::line_strong(),
    ));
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
    paint_grid(width, height, origin, window);
    let zero_y = gain_to_y(0.0, height);
    let live = settings.enabled;

    // The selected band on its own, shaded from 0 dB: what this band does to the sound.
    if let Some(band) = bands.get(selected).filter(|band| live && band.enabled) {
        let mut alone = settings.clone();
        alone.enabled = true;
        alone.preamp_db = 0.0;
        alone.bands = vec![*band];
        let points = response_points(&alone, width, height);
        paint_area(
            &points,
            zero_y,
            origin,
            theme::alpha(theme::brand(), BAND_FILL_ALPHA),
            window,
        );
    }

    // The summed response, drawn even while the equalizer is off, in a quieter colour. The
    // preamp is left out so the nodes sit on the curve; it has its own row under it.
    let mut summed = settings.clone();
    summed.enabled = true;
    summed.preamp_db = 0.0;
    summed.bands = bands.to_vec();
    let points = response_points(&summed, width, height);
    let color = if live { theme::ink() } else { theme::muted() };
    paint_area(
        &points,
        zero_y,
        origin,
        theme::alpha(color, CURVE_FILL_ALPHA),
        window,
    );
    let mut line = PathBuilder::stroke(px(CURVE_STROKE));
    for (index, &(x, y)) in points.iter().enumerate() {
        let at = point(origin.x + px(x), origin.y + px(y));
        if index == 0 {
            line.move_to(at);
        } else {
            line.line_to(at);
        }
    }
    if let Ok(path) = line.build() {
        window.paint_path(path, color);
    }

    // A node per band; the selected one is the accent, inside a soft ring.
    for (index, band) in bands.iter().enumerate() {
        let center = (
            freq_to_x(band.frequency, width),
            gain_to_y(node_gain(band), height),
        );
        let on = live && band.enabled;
        if index == selected {
            let ring = if on {
                theme::alpha(theme::brand(), 0.22)
            } else {
                theme::alpha(theme::muted(), 0.2)
            };
            paint_dot(center, SELECTED_RING_RADIUS, origin, ring, window);
            paint_dot(
                center,
                NODE_RADIUS + 1.0,
                origin,
                if on { theme::brand() } else { theme::muted() },
                window,
            );
        } else {
            // `muted`, not `faint`: on the docked card's tint `faint` all but vanishes.
            paint_dot(
                center,
                NODE_RADIUS,
                origin,
                if on { theme::ink() } else { theme::muted() },
                window,
            );
        }
    }
}

/// A small label over the curve, at a fraction of its width.
fn axis_label(text: &'static str) -> gpui_kit::Div {
    div()
        .absolute()
        .text_size(px(LABEL_SIZE))
        .line_height(px(LABEL_SIZE))
        .font_family(theme::mono_family())
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::faint())
        .child(text)
}

/// The readout over the node being dragged: `1.2 kHz · +3.0 dB`.
pub struct Readout {
    pub band: ParametricBand,
}

/// The curve, with its grid labels, and the readout over a dragged node. The caller adds the
/// pointer handlers; `bounds_out` gets the canvas's bounds for them.
pub fn curve(
    settings: EqualizerSettings,
    bands: Vec<ParametricBand>,
    selected: usize,
    readout: Option<Readout>,
    bounds_out: Rc<Cell<Bounds<Pixels>>>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let width = f32::from(bounds_out.get().size.width);
    let readout = readout.filter(|_| width > 0.0).map(|Readout { band }| {
        let x = freq_to_x(band.frequency, width);
        let y = gain_to_y(node_gain(&band), CURVE_HEIGHT);
        let left = (x - READOUT_WIDTH / 2.0).clamp(2.0, (width - READOUT_WIDTH - 2.0).max(2.0));
        // Under the node when there is no room above it.
        let top = if y - READOUT_GAP >= 2.0 {
            y - READOUT_GAP
        } else {
            y + READOUT_GAP - 14.0
        };
        let text = if band.filter_type.uses_gain() {
            format!(
                "{} · {}",
                format_frequency(band.frequency),
                format_gain(band.gain_db)
            )
        } else {
            format_frequency(band.frequency)
        };
        div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(READOUT_WIDTH))
            .flex()
            .justify_center()
            .child(
                div()
                    .px(px(theme::SPACE_3))
                    .py(px(theme::SPACE_1))
                    .rounded(px(theme::RADIUS_XS))
                    .bg(theme::ink())
                    .text_size(px(10.5))
                    .font_family(theme::mono_family())
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::on_ink())
                    .child(text),
            )
    });
    let gain_label = |text: &'static str, db: f64| {
        axis_label(text)
            .right(px(LABEL_INSET))
            .top(px(gain_to_y(db, CURVE_HEIGHT) - LABEL_SIZE - 2.0))
    };
    div()
        .id("parametric-eq-curve")
        .relative()
        .w_full()
        .h(px(CURVE_HEIGHT))
        .rounded(px(theme::RADIUS_SM))
        .bg(theme::hover_tint())
        .overflow_hidden()
        .cursor_crosshair()
        .child(
            canvas(
                move |bounds, _, _| bounds_out.set(bounds),
                move |bounds, _, window, _| {
                    paint_curve(bounds, &settings, &bands, selected, window)
                },
            )
            .size_full(),
        )
        .children(MAJOR_HZ.map(|(frequency, text)| {
            axis_label(text)
                .bottom(px(LABEL_INSET))
                .left(relative(
                    ((frequency / MIN_FREQ_HZ).log10() / DECADES) as f32,
                ))
                .ml(px(3.0))
        }))
        .child(gain_label("+6", 6.0))
        .child(gain_label("0", 0.0))
        .child(gain_label("−6", -6.0))
        .children(readout)
}
