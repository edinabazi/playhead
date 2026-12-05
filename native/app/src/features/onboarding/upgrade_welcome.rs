//! The upgrade's first step: what 1.0 is, beside the mark, then the numbers against 0.4 counting
//! down to where they are now, and what came across from the old library. The stats were
//! measured against 0.4 on macOS, on the same library.

use gpui_kit::{
    div, px, AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled,
    Window,
};

use super::facts::{self, CameWith};
use super::motion::{ease_out, rise, Clock};
use super::{layout, mark, new_flow, Onboarding};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon_stroke, Icon};

/// What 0.4 took, what 1.0 takes, how to write it, and what it's measured in.
struct Stat {
    was: f32,
    now: f32,
    decimals: usize,
    unit: fn(f32) -> &'static str,
    label: &'static str,
}

const STATS: [Stat; 4] = [
    Stat { was: 152.0, now: 17.0, decimals: 0, unit: |_| " MB", label: "to download, down from 152 MB" },
    Stat { was: 500.0, now: 290.0, decimals: 0, unit: |_| " MB", label: "of memory, down from about 500" },
    Stat {
        was: 4.0,
        now: 1.0,
        decimals: 0,
        unit: |n| if n.round() == 1.0 { " process" } else { " processes" },
        label: "where 0.4 ran four",
    },
    Stat { was: 0.3, now: 0.3, decimals: 1, unit: |_| " s", label: "to sort 100,000 tracks" },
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

fn stat(clock: Clock, index: usize, stat: &Stat) -> impl IntoElement {
    let delay = 0.4 + index as f32 * 0.08;
    let p = ease_out(clock.at(delay + 0.15, 1.3));
    let value = stat.was + (stat.now - stat.was) * p;
    let shown = format!("{value:.0$}", stat.decimals);
    rise(
        clock,
        delay,
        div()
            .pt(px(16.0))
            .border_t_1()
            .border_color(theme::hairline())
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .whitespace_nowrap()
                    .child(
                        div()
                            .text_size(px(34.0))
                            .line_height(px(40.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(shown),
                    )
                    .child(
                        div()
                            .pl(px(5.0))
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::muted())
                            .child((stat.unit)(value)),
                    ),
            )
            .child(
                div()
                    .text_style(TextStyle::Caption)
                    .text_color(theme::muted())
                    .child(stat.label),
            ),
    )
}

fn came_row(came: &CameWith) -> impl IntoElement {
    let plural = |n: usize, one: &str, many: &str| if n == 1 { one.to_string() } else { many.to_string() };
    // Tracks always show; the rest only when there's something to count.
    let items: Vec<(String, String)> = [
        (came.tracks, format!("tracks in {} {}", came.folders, plural(came.folders, "folder", "folders"))),
        (came.playlists, plural(came.playlists, "playlist", "playlists")),
        (came.hot_cues, plural(came.hot_cues, "hot cue", "hot cues")),
        (came.favourites, plural(came.favourites, "favourite", "favourites")),
    ]
    .into_iter()
    .enumerate()
    .filter(|(index, (count, _))| *index == 0 || *count > 0)
    .map(|(_, (count, label))| (number(count), label))
    .collect();
    div()
        .px(px(theme::SPACE_8))
        .py(px(20.0))
        .rounded(px(16.0))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::ground())
        .flex()
        .items_center()
        .gap(px(40.0))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .size(px(26.0))
                        .rounded_full()
                        .bg(theme::brand())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon_stroke(Icon::Check, 14.0, theme::on_brand(), 2.8)),
                )
                .child(div().text_style(TextStyle::BodyMedium).font_weight(FontWeight::SEMIBOLD).child("Came with you")),
        )
        .children(items.into_iter().map(|(value, label)| {
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(20.0))
                        .line_height(px(26.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(value),
                )
                .child(div().text_style(TextStyle::Caption).text_color(theme::muted()).child(label))
        }))
}

fn badge() -> impl IntoElement {
    div()
        .px(px(9.0))
        .rounded(px(7.0))
        .bg(theme::brand())
        .text_color(theme::on_brand())
        .font_family(theme::mono_family())
        .text_size(px(14.0))
        .line_height(px(24.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child("1.0")
}

pub fn welcome(this: &Onboarding, window: &Window, cx: &mut Context<Onboarding>) -> AnyElement {
    let clock = this.clock(cx);
    let width = f32::from(window.viewport_size().width);
    let came = facts::came_with(&this.stores.library, cx);
    let words = div()
        .flex_1()
        .min_w_0()
        .child(rise(
            clock,
            0.0,
            div().flex().items_center().gap(px(12.0)).child(layout::wordmark(28.0)).child(badge()),
        ))
        .child(rise(clock, 0.1, layout::heading("Rebuilt from", 60.0, 64.0)).mt(px(36.0)))
        .child(rise(clock, 0.16, layout::heading("the ground up.", 60.0, 64.0)))
        .child(rise(
            clock,
            0.24,
            layout::subline(
                "Playhead is a real native app now, not a web page in a wrapper. Your library came \
                 across exactly as it was, so there's nothing to redo.",
                520.0,
            ),
        ));
    let hero = div()
        .flex()
        .items_center()
        .gap(px(56.0))
        .child(words)
        .child(mark::hero(clock, new_flow::hero_width(width) * 0.82));
    let stats = div()
        .mt(px(40.0))
        .grid()
        .grid_cols(4)
        .gap(px(28.0))
        .children(STATS.iter().enumerate().map(|(index, s)| stat(clock, index, s)));
    layout::page()
        .child(layout::frame(
            div()
                .child(hero)
                .child(stats)
                .child(rise(clock, 0.78, came_row(&came)).mt(px(28.0))),
        ))
        .child(layout::nav(
            clock,
            Some(("Skip all this", Box::new(cx.listener(|this, _, _, cx| this.finish(cx))))),
            None,
            ("Next", Box::new(cx.listener(|this, _, _, cx| this.next(cx)))),
        ))
        .into_any_element()
}
