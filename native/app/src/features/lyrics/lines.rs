//! The lyric lines (`LyricLines` in `LyricsPanel.tsx`). Synced lines light up as they play and
//! seek when clicked; scrolling by hand stops following until Follow playback is pressed.

use gpui_kit::{
    div, prelude::*, px, relative, AnyElement, Context, FontWeight, IntoElement, Styled,
};
use playhead_model::format;
use playhead_model::lyrics::Lyrics;

use super::panel::LyricsPanel;
use crate::theme;
use crate::widgets::button::ButtonSize;
use crate::widgets::icon::Icon;
use crate::widgets::{Button, ButtonVariant};

/// `clamp(20px, 2.7vw, 30px)` at the default window width.
const SYNCED_SIZE: f32 = 26.0;

fn synced_line(
    panel: &LyricsPanel,
    index: usize,
    time: f64,
    text: String,
    cx: &mut Context<LyricsPanel>,
) -> AnyElement {
    let active = panel.active == Some(index);
    let group = format!("lyric-{index}");
    let color = if active {
        theme::foreground()
    } else {
        theme::text_secondary().opacity(0.6)
    };
    div()
        .id(("lyric", index))
        .group(group.clone())
        .w_full()
        .flex()
        .items_baseline()
        .gap(px(12.0))
        .py(px(12.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .text_color(color)
        .hover(|style| style.text_color(theme::foreground()))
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
                .text_size(px(10.0))
                .text_color(theme::text_secondary())
                .invisible()
                .group_hover(group, |style| style.visible())
                .child(format::duration(time)),
        )
        .into_any_element()
}

fn plain_line(index: usize, text: String) -> AnyElement {
    div()
        .id(("lyric", index))
        .min_h(px(28.0))
        .py(px(4.0))
        .text_size(px(20.0))
        .line_height(relative(1.7))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::foreground().opacity(0.8))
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
                .px(px(24.0))
                .pt(px(if synced { 40.0 } else { 32.0 }))
                .pb(px(32.0))
                .children(rows)
                // Room for the last lines to reach the middle (`pb-[40vh]`).
                .when(synced, |list| list.child(div().h(px(280.0)))),
        )
        .when(synced && !following, |column| {
            column.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(44.0))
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
                .mx(px(16.0))
                .h(px(28.0))
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .text_size(px(10.0))
                .text_color(theme::text_secondary().opacity(0.6))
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
