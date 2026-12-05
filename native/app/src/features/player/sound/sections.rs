//! The Sound panel's headphone crossfeed, volume boost, and DJ tempo / pitch fader sections.

use gpui_kit::{
    canvas, div, fill, point, prelude::*, px, size, Bounds, Context, FontWeight, IntoElement,
    MouseButton, ParentElement, Pixels, SharedString, Styled, Window,
};

use super::{parts, SoundPanel, TempoRange};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::Switch;

const FADER_HEIGHT: f32 = 30.0;
const FADER_INSET_X: f32 = 8.0;
const THUMB_W: f32 = 12.0;
const THUMB_H: f32 = 18.0;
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

fn format_percent(percent: f64) -> String {
    if percent.abs() < 0.05 {
        "0.0%".into()
    } else if percent > 0.0 {
        format!("+{percent:.1}%")
    } else {
        format!("{percent:.1}%")
    }
}

fn paint_fader(bounds: Bounds<Pixels>, rate: f64, range: TempoRange, window: &mut Window) {
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    if width <= 2.0 * FADER_INSET_X {
        return;
    }
    let origin = bounds.origin;
    let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));
    let travel = width - 2.0 * FADER_INSET_X;
    let center_x = FADER_INSET_X + travel * 0.5;
    let center_y = height * 0.5;

    // Subtle DJ fader scale ticks (-100%, -50%, 0%, +50%, +100% of active range)
    for frac in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
        let tx = FADER_INSET_X + frac * travel;
        let is_center = (frac - 0.5).abs() < 0.01;
        let tick_h = if is_center { 12.0 } else { 6.0 };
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

    // Track groove
    let rail_h = 3.0f32;
    let mut rail = fill(
        Bounds::new(
            at(FADER_INSET_X, center_y - rail_h * 0.5),
            size(px(travel), px(rail_h)),
        ),
        theme::wash(),
    );
    rail.corner_radii = gpui_kit::Corners::all(px(1.5));
    window.paint_quad(rail);

    // Compute normalized thumb position (-1..+1 clamped to active range)
    let max_pct = range.max_percent();
    let pct = ((rate - 1.0) * 100.0).clamp(-max_pct, max_pct);
    let norm = ((pct / max_pct) * 0.5 + 0.5) as f32;
    let thumb_x = FADER_INSET_X + norm * travel;
    let pitched = pct.abs() >= 0.05;

    // Active center-origin fill
    if pitched {
        let left = thumb_x.min(center_x);
        let fill_w = (thumb_x - center_x).abs();
        let mut active = fill(
            Bounds::new(
                at(left, center_y - rail_h * 0.5),
                size(px(fill_w), px(rail_h)),
            ),
            theme::brand(),
        );
        active.corner_radii = gpui_kit::Corners::all(px(1.5));
        window.paint_quad(active);
    }

    // Fader cap with center hairline notch (like a CDJ pitch fader)
    let mut cap = fill(
        Bounds::new(
            at(thumb_x - THUMB_W * 0.5, center_y - THUMB_H * 0.5),
            size(px(THUMB_W), px(THUMB_H)),
        ),
        if pitched { theme::brand() } else { theme::ink() },
    );
    cap.corner_radii = gpui_kit::Corners::all(px(3.0));
    window.paint_quad(cap);

    window.paint_quad(fill(
        Bounds::new(
            at(thumb_x - 0.5, center_y - 4.0),
            size(px(1.0), px(8.0)),
        ),
        if pitched {
            theme::on_brand()
        } else {
            theme::on_ink()
        },
    ));
}

impl SoundPanel {
    pub(super) fn commit_tempo(&mut self, rate: f64, cx: &mut Context<Self>) {
        self.tempo_draft = None;
        self.playback.update(cx, |playback, cx| {
            playback.edit_settings(cx, |settings| settings.playback_rate = rate)
        });
    }

    pub(super) fn drag_tempo_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let rate = rate_at_x(self.tempo_bounds.get(), x, self.tempo_range);
        self.tempo_draft = Some(rate);
        cx.notify();
    }

    pub(super) fn crossfeed_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let crossfeed = self
            .library
            .read(cx)
            .shell()
            .settings
            .playback
            .crossfeed_enabled;
        parts::section()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme::SPACE_6))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(parts::heading("Headphone crossfeed"))
                    .child(parts::note(
                        "Subtle BS2B stereo blend for natural headphone imaging",
                    )),
            )
            .child(
                Switch::new("headphone-crossfeed")
                    .checked(crossfeed)
                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                        let checked = *checked;
                        this.playback.update(cx, |playback, cx| {
                            playback.edit_settings(cx, |settings| {
                                settings.crossfeed_enabled = checked
                            })
                        });
                    })),
            )
    }

    pub(super) fn boost_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let boost = self
            .library
            .read(cx)
            .shell()
            .settings
            .playback
            .volume_boost_enabled;
        parts::section()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme::SPACE_6))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(parts::heading("Volume boost"))
                    .child(parts::note("Up to 200 %, with a limiter on the peaks")),
            )
            .child(
                Switch::new("volume-boost")
                    .checked(boost)
                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                        let checked = *checked;
                        this.playback.update(cx, |playback, cx| {
                            playback.edit_settings(cx, |settings| {
                                settings.volume_boost_enabled = checked
                            })
                        });
                    })),
            )
    }

    /// DJ-oriented Tempo / Pitch control: selectable CDJ ranges (±6%, ±8%, ±16%, WIDE),
    /// center-detent fader, Master Tempo (key lock), fine nudge steppers, and live effective BPM.
    pub(super) fn speed_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (saved_rate, master_tempo) = {
            let settings = &self.library.read(cx).shell().settings.playback;
            (settings.playback_rate, settings.preserve_pitch)
        };
        let rate = self.tempo_draft.unwrap_or(saved_rate);
        let percent = rate_to_percent(rate);
        let pitched = percent.abs() >= 0.05;
        let range = self.tempo_range;
        let step = range.step_percent();

        let track_bpm = self
            .playback
            .read(cx)
            .track()
            .and_then(|t| t.bpm.filter(|&b| b > 0.0));
        let mut readout_parts = vec![format_percent(percent)];
        if let Some(bpm) = track_bpm {
            readout_parts.push(format!("{:.1} BPM", bpm * rate));
        }
        if !master_tempo && pitched {
            let st = rate_to_semitones(rate);
            if st >= 0.0 {
                readout_parts.push(format!("+{st:.1} st"));
            } else {
                readout_parts.push(format!("{st:.1} st"));
            }
        }
        let readout = readout_parts.join(" · ");

        let range_chips: Vec<_> = TempoRange::ALL
            .into_iter()
            .map(|opt| {
                let active = opt == range;
                div()
                    .id(SharedString::from(format!("tempo-range-{}", opt.label())))
                    .px(px(theme::SPACE_2 + 2.0))
                    .py(px(2.0))
                    .rounded(px(theme::RADIUS_XS))
                    .cursor_pointer()
                    .bg(if active {
                        theme::wash()
                    } else {
                        theme::alpha(theme::ink(), 0.0)
                    })
                    .hover(|s| s.bg(theme::wash_tint()))
                    .font_family(theme::mono_family())
                    .text_size(px(10.0))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active { theme::ink() } else { theme::muted() })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tempo_range = opt;
                        let current_pct = rate_to_percent(
                            this.library.read(cx).shell().settings.playback.playback_rate,
                        );
                        if current_pct.abs() > opt.max_percent() {
                            let clamped = percent_to_rate(current_pct, opt);
                            this.commit_tempo(clamped, cx);
                        } else {
                            cx.notify();
                        }
                    }))
                    .child(opt.label())
            })
            .collect();

        let nudge_btn = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .h(px(20.0))
                .px(px(theme::SPACE_2 + 2.0))
                .rounded(px(theme::RADIUS_XS))
                .bg(theme::wash_tint())
                .hover(|s| s.bg(theme::wash()))
                .cursor_pointer()
                .font_family(theme::mono_family())
                .text_size(px(10.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::ink())
                .child(label)
        };

        let bounds_cell = self.tempo_bounds.clone();
        let fader = div()
            .id("dj-tempo-fader")
            .relative()
            .w_full()
            .h(px(FADER_HEIGHT))
            .cursor_ew_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui_kit::MouseDownEvent, _, cx| {
                    if event.click_count == 2 {
                        this.dragging_tempo = false;
                        this.commit_tempo(1.0, cx);
                        return;
                    }
                    this.dragging_tempo = true;
                    this.drag_tempo_to(event.position.x, cx);
                }),
            )
            .child(
                canvas(
                    move |b, _, _| bounds_cell.set(b),
                    move |b, _, window, _| paint_fader(b, rate, range, window),
                )
                .size_full(),
            );

        let max_label = format!("+{}%", range.max_percent() as i32);
        let min_label = format!("-{}%", range.max_percent() as i32);

        parts::section()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(theme::SPACE_5))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(parts::heading("Tempo"))
                            .child(
                                div()
                                    .id("tempo-readout")
                                    .mt(px(2.0))
                                    .font_family(theme::mono_family())
                                    .text_style(TextStyle::Caption)
                                    .text_color(if pitched {
                                        theme::brand()
                                    } else {
                                        theme::muted()
                                    })
                                    .when(pitched, |el| {
                                        el.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                                            this.commit_tempo(1.0, cx);
                                        }))
                                    })
                                    .child(readout),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::SPACE_3))
                            .text_style(TextStyle::Footnote)
                            .text_color(theme::muted())
                            .child("Master Tempo")
                            .child(Switch::new("keep-pitch").checked(master_tempo).on_change(
                                cx.listener(|this, checked: &bool, _, cx| {
                                    let checked = *checked;
                                    this.playback.update(cx, |playback, cx| {
                                        playback.edit_settings(cx, |settings| {
                                            settings.preserve_pitch = checked
                                        })
                                    });
                                }),
                            )),
                    ),
            )
            .child(
                div()
                    .mt(px(theme::SPACE_4))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(theme::SPACE_3))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::SPACE_1))
                            .children(range_chips),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::SPACE_1))
                            .child(nudge_btn("tempo-dec", "−").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let cur = rate_to_percent(
                                        this.library
                                            .read(cx)
                                            .shell()
                                            .settings
                                            .playback
                                            .playback_rate,
                                    );
                                    let next = percent_to_rate(cur - step, range);
                                    this.commit_tempo(next, cx);
                                },
                            )))
                            .child(nudge_btn("tempo-reset", "0%").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.commit_tempo(1.0, cx);
                                },
                            )))
                            .child(nudge_btn("tempo-inc", "+").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let cur = rate_to_percent(
                                        this.library
                                            .read(cx)
                                            .shell()
                                            .settings
                                            .playback
                                            .playback_rate,
                                    );
                                    let next = percent_to_rate(cur + step, range);
                                    this.commit_tempo(next, cx);
                                },
                            ))),
                    ),
            )
            .child(div().mt(px(theme::SPACE_3)).child(fader))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(FADER_INSET_X))
                    .font_family(theme::mono_family())
                    .text_size(px(9.5))
                    .text_color(theme::faint())
                    .child(min_label)
                    .child("0%")
                    .child(max_label),
            )
    }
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

        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(216.0), px(30.0)));
        // Dead-center and slightly off-center snap cleanly to 1.000
        assert_eq!(rate_at_x(bounds, px(108.0), TempoRange::Eight), 1.0);
        assert_eq!(rate_at_x(bounds, px(110.0), TempoRange::Eight), 1.0);
        // Far left / right hit exact ±8%
        assert!((rate_at_x(bounds, px(8.0), TempoRange::Eight) - 0.92).abs() < 1e-9);
        assert!((rate_at_x(bounds, px(208.0), TempoRange::Eight) - 1.08).abs() < 1e-9);
    }
}
