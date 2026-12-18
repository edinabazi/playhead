//! The upgrade's first step, centred: what 1.0 is and what came across, then 1.0's numbers
//! against 0.4's under it, counting down to where they are now. The numbers
//! were measured against 0.4 on macOS, on the same library.

use gpui_kit::{
    div, prelude::*, px, AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, Window,
};

use super::facts::{self, CameWith};
use super::motion::{ease_out, rise, Clock};
use super::{layout, Onboarding};
use crate::widgets::button::{Button, ButtonSize};
use crate::theme::{self, TextStyle, TypeStyled};

const TABLE_W: f32 = 480.0;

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


/// One measure, read top to bottom: what it is, 1.0's number counting down to where it is now,
/// and 0.4's number under it. The number is the only thing in ink.
fn measure(clock: Clock, index: usize, measure: &Measure) -> impl IntoElement {
    let delay = 0.3 + index as f32 * 0.07;
    let p = ease_out(clock.at(delay + 0.2, 1.4));
    let value = measure.was + (measure.now - measure.was) * p;
    let cell = div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .py(px(theme::SPACE_7))
        .when(index > 0, |cell| cell.border_l_1().border_color(theme::hairline()));
    cell.child(rise(
        clock,
        delay,
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(div().text_style(TextStyle::Footnote).text_color(theme::muted()).child(measure.label))
            .child(div().mt(px(theme::SPACE_3)).child(layout::title(&with_unit(value, measure.unit), 30.0, 36.0, theme::ink())))
            .child(
                div()
                    .mt(px(theme::SPACE_2))
                    .text_style(TextStyle::Caption)
                    .text_color(theme::muted())
                    .child(SharedString::from(format!("was {}", with_unit(measure.was, measure.unit)))),
            ),
    ))
}

/// 1.0 against 0.4: three numbers side by side in one quiet panel, with what they're measured
/// against under it.
fn table(clock: Clock) -> impl IntoElement {
    div()
        .flex_none()
        .w(px(TABLE_W))
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .w_full()
                .flex()
                .rounded(px(theme::RADIUS_LG))
                .bg(theme::wash_tint())
                .children(MEASURES.iter().enumerate().map(|(index, m)| measure(clock, index, m))),
        )
        .child(rise(
            clock,
            0.55,
            div()
                .mt(px(theme::SPACE_5))
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child("Compared with 0.4, measured on a Mac with the same library"),
        ))
}

/// What came across, in the player's format-line style: "263 tracks · 7 folders · 2 playlists".
fn came_line(came: &CameWith) -> SharedString {
    let plural = |n: usize, one: &str, many: &str| format!("{} {}", number(n), if n == 1 { one } else { many });
    let parts: Vec<String> = [
        (came.tracks, "track", "tracks"),
        (came.folders, "folder", "folders"),
        (came.playlists, "playlist", "playlists"),
        (came.hot_cues, "hot cue", "hot cues"),
        (came.favourites, "favourite", "favourites"),
    ]
    .into_iter()
    .enumerate()
    .filter(|(index, (count, _, _))| *index == 0 || *count > 0)
    .map(|(_, (count, one, many))| plural(count, one, many))
    .collect();
    format!("{} came across", parts.join(" · ")).into()
}

pub fn welcome(this: &Onboarding, _: &Window, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    let came = facts::came_with(&this.stores.library, cx);
    layout::page()
        .child(layout::frame(
            div()
                .w_full()
                .max_w(px(layout::COLUMN))
                .flex()
                .flex_col()
                .items_center()
                .child(layout::hero(clock, "Playhead 1.0", "Same library, whole new player", Some(came_line(&came))))
                .child(div().mt(px(theme::SPACE_9 + theme::SPACE_6)).child(table(clock)))
                .child(rise(
                    clock,
                    0.6,
                    div().mt(px(theme::SPACE_9 + theme::SPACE_6)).child(
                        Button::new("onboarding-start", "See what's new")
                            .size(ButtonSize::Large)
                            .on_click(cx.listener(|this, _, _, cx| this.next(cx))),
                    ),
                )),
        ))
        .into_any_element()
}
