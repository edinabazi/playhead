//! The upgrade's first step, in two columns: what 1.0 is and what came across on the left, and
//! 1.0 against 0.4 on the right, its numbers counting down to where they are now. The numbers
//! were measured against 0.4 on macOS, on the same library.

use gpui_kit::{
    div, px, AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, Window,
};

use super::facts::{self, CameWith};
use super::motion::{ease_out, rise, Clock};
use super::{layout, Onboarding};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon_stroke, Icon};

const TABLE_W: f32 = 380.0;
const VALUE_W: f32 = 88.0;

/// One line of the table: what's measured, 0.4's number, 1.0's, and the unit.
struct Measure {
    label: &'static str,
    was: f32,
    now: f32,
    unit: &'static str,
}

const MEASURES: [Measure; 3] = [
    Measure { label: "Download", was: 152.0, now: 17.0, unit: "MB" },
    Measure { label: "Memory in use", was: 500.0, now: 290.0, unit: "MB" },
    Measure { label: "Processes", was: 4.0, now: 1.0, unit: "" },
];

pub fn number(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn with_unit(value: f32, unit: &str) -> SharedString {
    if unit.is_empty() {
        format!("{value:.0}").into()
    } else {
        format!("{value:.0} {unit}").into()
    }
}

/// A right-aligned value in the numbers' font.
fn mono(size: f32) -> gpui_kit::Div {
    div()
        .font_family(theme::mono_family())
        .text_size(px(size))
        .whitespace_nowrap()
        .flex()
        .justify_end()
        .w(px(VALUE_W))
}

fn measure_row(clock: Clock, index: usize, measure: &Measure) -> impl IntoElement {
    let delay = 0.3 + index as f32 * 0.07;
    let p = ease_out(clock.at(delay + 0.2, 1.4));
    let value = measure.was + (measure.now - measure.was) * p;
    rise(
        clock,
        delay,
        div()
            .h(px(56.0))
            .flex()
            .items_center()
            .border_t_1()
            .border_color(theme::hairline())
            .child(div().flex_1().text_style(TextStyle::Body).child(measure.label))
            .child(
                mono(13.5)
                    .text_color(theme::faint())
                    .child(with_unit(measure.was, measure.unit)),
            )
            .child(mono(17.0).text_color(theme::ink()).child(with_unit(value, measure.unit))),
    )
}

/// 1.0 against 0.4.
fn table(clock: Clock) -> impl IntoElement {
    let head = |text: &'static str| mono(12.5).text_color(theme::muted()).child(text);
    div()
        .flex_none()
        .w(px(TABLE_W))
        .child(rise(
            clock,
            0.22,
            div()
                .h(px(32.0))
                .flex()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .text_style(TextStyle::Footnote)
                        .text_color(theme::muted())
                        .child("Against the old app"),
                )
                .child(head("0.4"))
                .child(head("1.0")),
        ))
        .children(MEASURES.iter().enumerate().map(|(index, m)| measure_row(clock, index, m)))
        .child(rise(
            clock,
            0.55,
            div()
                .pt(px(12.0))
                .border_t_1()
                .border_color(theme::hairline())
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child("Measured on a Mac with the same library. Sorting 100,000 tracks takes 0.3 s."),
        ))
}

/// What came across, as one line: the counts in the numbers' font, the words quieter.
fn came_line(came: &CameWith) -> impl IntoElement {
    let plural = |n: usize, one: &'static str, many: &'static str| if n == 1 { one } else { many };
    let items: Vec<(usize, &'static str)> = [
        (came.tracks, plural(came.tracks, "track", "tracks")),
        (came.folders, plural(came.folders, "folder", "folders")),
        (came.playlists, plural(came.playlists, "playlist", "playlists")),
        (came.hot_cues, plural(came.hot_cues, "hot cue", "hot cues")),
        (came.favourites, plural(came.favourites, "favourite", "favourites")),
    ]
    .into_iter()
    .enumerate()
    .filter(|(index, (count, _))| *index == 0 || *count > 0)
    .map(|(_, item)| item)
    .collect();
    div()
        .flex()
        .items_center()
        .flex_wrap()
        .gap_x(px(16.0))
        .gap_y(px(6.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .size(px(18.0))
                        .rounded_full()
                        .bg(theme::brand())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon_stroke(Icon::Check, 11.0, theme::on_brand(), 3.0)),
                )
                .child(div().text_style(TextStyle::Footnote).child("Came across")),
        )
        .children(items.into_iter().map(|(count, label)| {
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .child(
                    div()
                        .font_family(theme::mono_family())
                        .text_size(px(13.5))
                        .line_height(px(17.5))
                        .child(SharedString::from(number(count))),
                )
                .child(
                    div()
                        .text_style(TextStyle::Footnote)
                        .text_color(theme::muted())
                        .child(label),
                )
        }))
}

pub fn welcome(this: &Onboarding, _: &Window, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    let came = facts::came_with(&this.stores.library, cx);
    let words = div()
        .flex_1()
        .min_w_0()
        .max_w(px(520.0))
        .child(rise(
            clock,
            0.0,
            div()
                .flex()
                .items_end()
                .gap(px(8.0))
                .child(layout::wordmark(22.0))
                .child(
                    div()
                        .font_family(theme::mono_family())
                        .text_size(px(13.0))
                        .line_height(px(16.0))
                        .text_color(theme::muted())
                        .child("1.0"),
                ),
        ))
        .child(rise(clock, 0.08, layout::display("Same library.", theme::ink(), layout::Align::Left)).mt(px(36.0)))
        .child(rise(clock, 0.13, layout::display("Whole new player.", theme::muted(), layout::Align::Left)))
        .child(rise(
            clock,
            0.2,
            layout::subline(
                "Playhead is a real native app now, not a web page in a wrapper. It opens faster, \
                 uses a lot less, and everything you had came across as it was.",
                460.0,
            ),
        ))
        .child(rise(clock, 0.28, came_line(&came)).mt(px(28.0)));
    layout::page()
        .child(layout::frame(
            div()
                .min_h_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(64.0))
                .child(words)
                .child(table(clock)),
        ))
        .child(layout::nav(
            clock,
            Some(("Skip all this", Box::new(cx.listener(|this, _, _, cx| this.finish(cx))))),
            None,
            ("Next", Box::new(cx.listener(|this, _, _, cx| this.next(cx)))),
        ))
        .into_any_element()
}
