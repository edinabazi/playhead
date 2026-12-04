//! The lyric lines (`LyricLines` in `LyricsPanel.tsx`). Synced lines light up as they play and
//! seek when clicked; scrolling by hand stops following until Follow playback is pressed.

use gpui_kit::{
    div, prelude::*, px, relative, AnyElement, Context, FontWeight, IntoElement, Styled,
};
use playhead_model::format;
use playhead_model::lyrics::Lyrics;

use super::panel::LyricsPanel;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::button::ButtonSize;
use crate::widgets::icon::Icon;
use crate::widgets::{Button, ButtonVariant};

/// `clamp(20px, 2.7vw, 30px)` at the default window width.
const SYNCED_SIZE: f32 = 26.0;
/// Lyrics without times, smaller and calmer than synced ones.
const PLAIN_SIZE: f32 = 20.0;
const PLAIN_MIN_HEIGHT: f32 = 28.0;
/// Room below the last synced line so it can reach the middle.
const TAIL: f32 = 280.0;
/// The hint line under the lyrics, and the Follow button just above it.
const FOOTER: f32 = 28.0;
const FOLLOW_BOTTOM: f32 = 44.0;

fn synced_line(
    panel: &LyricsPanel,
    index: usize,
    time: f64,
    text: String,
    cx: &mut Context<LyricsPanel>,
) -> AnyElement {
    let active = panel.active == Some(index);
    let group = format!("lyric-{index}");
    let color = if active { theme::ink() } else { theme::faint() };
    div()
        .id(("lyric", index))
        .group(group.clone())
        .w_full()
        .flex()
        .items_baseline()
        .gap(px(theme::SPACE_5))
        .py(px(theme::SPACE_5))
        .rounded(px(theme::RADIUS_SM))
        .text_color(color)
        .hover(|style| style.text_color(theme::ink()))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.playback
                .update(cx, |playback, cx| playback.seek_to(time, cx));
            this.follow(cx);
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(SYNCED_SIZE))
                .line_height(relative(1.45))
                .font_weight(FontWeight::SEMIBOLD)
                .child(if text.is_empty() {
                    "···".into()
                } else {
                    text
                }),
        )
        .child(
            div()
                .flex_none()
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .invisible()
                .group_hover(group, |style| style.visible())
                .child(format::duration(time)),
        )
        .into_any_element()
}

fn plain_line(index: usize, text: String) -> AnyElement {
    div()
        .id(("lyric", index))
        .min_h(px(PLAIN_MIN_HEIGHT))
        .py(px(theme::SPACE_2))
        .text_size(px(PLAIN_SIZE))
        .line_height(relative(1.7))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::ink())
        .child(if text.is_empty() {
            "\u{a0}".into()
        } else {
            text
        })
        .into_any_element()
}

pub fn lines(panel: &LyricsPanel, lyrics: Lyrics, cx: &mut Context<LyricsPanel>) -> AnyElement {
    let synced = lyrics.synced;
    let rows: Vec<AnyElement> = lyrics
        .lines
        .into_iter()
        .enumerate()
        .map(|(index, line)| match line.time {
            Some(time) => synced_line(panel, index, time, line.text, cx),
            None => plain_line(index, line.text),
        })
        .collect();
    let following = panel.following;
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(
            div()
                .id("lyric-lines")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&panel.scroll)
                .on_scroll(cx.listener(|this, _, _, cx| {
                    if this.following {
                        this.following = false;
                        cx.notify();
                    }
                }))
                .px(px(theme::SPACE_8))
                .pt(px(if synced {
                    theme::SPACE_9 + theme::SPACE_3
                } else {
                    theme::SPACE_9
                }))
                .pb(px(theme::SPACE_9))
                .children(rows)
                // Room for the last lines to reach the middle (`pb-[40vh]`).
                .when(synced, |list| list.child(div().h(px(TAIL)))),
        )
        .when(synced && !following, |column| {
            column.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(FOLLOW_BOTTOM))
                    .flex()
                    .justify_center()
                    .child(
                        Button::new("lyrics-follow", "Follow playback")
                            .variant(ButtonVariant::Secondary)
                            .size(ButtonSize::Small)
                            .leading(Icon::ArrowDown)
                            .on_click(cx.listener(|this, _, _, cx| this.follow(cx))),
                    ),
            )
        })
        .child(
            div()
                .mx(px(theme::SPACE_6))
                .h(px(FOOTER))
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child(if synced {
                    "Click a line to seek"
                } else {
                    "These lyrics have no timestamps"
                })
                .child(if synced && following {
                    "Following playback"
                } else {
                    ""
                }),
        )
        .into_any_element()
}
