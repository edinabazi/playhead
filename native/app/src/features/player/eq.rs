//! The equalizer's response curve and its vertical band sliders (`EqualizerControls.tsx`).

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    canvas, div, fill, point, prelude::*, px, size, Bounds, Hsla, IntoElement, ParentElement,
    PathBuilder, Pixels, Styled, Window,
};
use playhead_model::audio::equalizer::{self, GAIN_LIMIT_DB};
use playhead_model::settings::EqualizerSettings;

use crate::theme;

pub const SLIDER_HEIGHT: f32 = 104.0;
/// The frequency and gain labels, in mono.
const LABEL_SIZE: f32 = 10.0;
const THUMB_HEIGHT: f32 = 8.0;
const CURVE_HEIGHT: f32 = 84.0;
const MIN_FREQUENCY: f64 = 20.0;
const DECADES: f64 = 3.0;
const CURVE_POINTS: usize = 141;
/// The curve: a 2 px line over an ink wash.
const CURVE_STROKE: f32 = 2.0;
const CURVE_FILL_ALPHA: f32 = 0.08;
/// The 100 / 1k / 10k marks, just inside the curve's bottom-left of each frequency.
const MARK_BOTTOM: f32 = 3.0;
const MARK_INSET: f32 = 4.0;
/// A band: its label row, track width, rail inset and thumb inset.
const LABEL_ROW: f32 = 14.0;
const BAND_GAP: f32 = 6.0;
const BAND_WIDTH: f32 = 22.0;
const RAIL: f32 = 2.0;
const RAIL_LEFT: f32 = (BAND_WIDTH - RAIL) / 2.0;
const THUMB_INSET: f32 = 3.0;
const THUMB_RADIUS: f32 = 3.0;
const DISABLED_OPACITY: f32 = 0.45;

pub fn format_gain(gain_db: f64) -> String {
    if gain_db == 0.0 {
        "0".into()
    } else if gain_db > 0.0 {
        format!("+{gain_db}")
    } else {
        format!("{gain_db}")
    }
}

fn paint_curve(bounds: Bounds<Pixels>, settings: &EqualizerSettings, window: &mut Window) {
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    if width <= 0.0 {
        return;
    }
    let origin = bounds.origin;
    let x = |frequency: f64| ((frequency / MIN_FREQUENCY).log10() / DECADES) as f32 * width;
    let y = |gain_db: f64| height / 2.0 - (gain_db / GAIN_LIMIT_DB) as f32 * (height / 2.0 - 6.0);
    let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));
    for frequency in [100.0, 1000.0, 10000.0] {
        window.paint_quad(fill(
            Bounds::new(at(x(frequency), 0.0), size(px(1.0), px(height))),
            theme::hairline(),
        ));
    }
    window.paint_quad(fill(
        Bounds::new(at(0.0, y(0.0)), size(px(width), px(1.0))),
        theme::line_strong(),
    ));
    let points: Vec<(f32, f32)> = (0..CURVE_POINTS)
        .map(|index| {
            let frequency =
                MIN_FREQUENCY * 10f64.powf(index as f64 / (CURVE_POINTS - 1) as f64 * DECADES);
            let gain =
                equalizer::response_db(settings, frequency).clamp(-GAIN_LIMIT_DB, GAIN_LIMIT_DB);
            (x(frequency), y(gain))
        })
        .collect();
    let color: Hsla = if settings.enabled {
        theme::ink()
    } else {
        theme::muted()
    };
    let mut area = PathBuilder::fill();
    area.move_to(at(0.0, y(0.0)));
    for &(px_, py) in &points {
        area.line_to(at(px_, py));
    }
    area.line_to(at(width, y(0.0)));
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
}

/// The curve with the 100 / 1k / 10k marks under it.
pub fn curve(settings: EqualizerSettings) -> impl IntoElement {
    let mark = |label: &'static str, frequency: f64| {
        div()
            .absolute()
            .bottom(px(MARK_BOTTOM))
            .left(gpui_kit::relative(
                ((frequency / MIN_FREQUENCY).log10() / DECADES) as f32,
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
        .relative()
        .w_full()
        .h(px(CURVE_HEIGHT))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| paint_curve(bounds, &settings, window),
            )
            .size_full(),
        )
        .child(mark("100", 100.0))
        .child(mark("1k", 1000.0))
        .child(mark("10k", 10000.0))
}

/// The gain a pointer at `y` asks for on a slider laid out in `bounds`, in half-dB steps.
pub fn gain_at(bounds: Bounds<Pixels>, y: Pixels) -> f64 {
    let center = SLIDER_HEIGHT / 2.0;
    let travel = center - THUMB_HEIGHT;
    let offset = center - f32::from(y - bounds.origin.y);
    let gain = ((offset / travel) as f64 * GAIN_LIMIT_DB * 2.0).round() / 2.0;
    gain.clamp(-GAIN_LIMIT_DB, GAIN_LIMIT_DB)
}

/// One band: the value above, the track with its fill and thumb, the label below. The track
/// records its bounds so the panel can follow a drag that leaves it.
pub fn band_slider(
    id: impl Into<gpui_kit::ElementId>,
    label: &'static str,
    gain_db: f64,
    disabled: bool,
    bounds: Rc<Cell<Bounds<Pixels>>>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let center = SLIDER_HEIGHT / 2.0;
    let travel = center - THUMB_HEIGHT;
    let thumb = center - (gain_db / GAIN_LIMIT_DB) as f32 * travel;
    let mono = |text: String, color: Hsla| {
        div()
            .h(px(LABEL_ROW))
            .text_size(px(LABEL_SIZE))
            .line_height(px(LABEL_SIZE))
            .font_family(theme::mono_family())
            .font_weight(gpui_kit::FontWeight::MEDIUM)
            .text_color(color)
            .child(text)
    };
    div()
        .id(id)
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(BAND_GAP))
        .when(disabled, |band| band.opacity(DISABLED_OPACITY))
        .child(mono(format_gain(gain_db), theme::muted()))
        .child(
            div()
                .relative()
                .w(px(BAND_WIDTH))
                .h(px(SLIDER_HEIGHT))
                .cursor_ns_resize()
                .child(
                    canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                        .size_full()
                        .absolute()
                        .inset_0(),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(RAIL_LEFT))
                        .w(px(RAIL))
                        .rounded_full()
                        .bg(theme::wash()),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(THUMB_INSET))
                        .right(px(THUMB_INSET))
                        .top(px(center))
                        .h(px(1.0))
                        .bg(theme::line_strong()),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(RAIL_LEFT))
                        .w(px(RAIL))
                        .top(px(thumb.min(center)))
                        .h(px((thumb - center).abs()))
                        .bg(theme::ink()),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(THUMB_INSET))
                        .right(px(THUMB_INSET))
                        .top(px(thumb - THUMB_HEIGHT / 2.0))
                        .h(px(THUMB_HEIGHT))
                        .rounded(px(THUMB_RADIUS))
                        .bg(theme::ink())
                        .shadow_md(),
                ),
        )
        .child(mono(label.to_string(), theme::muted()))
}
