//! The player's bottom row: the track info line, shuffle / previous / play / next / repeat, the
//! limiter badge and the volume scrubber.

use gpui_kit::{
    div, prelude::*, px, App, Entity, FontWeight, IntoElement, ParentElement, RenderOnce, Styled,
    Window,
};
use playhead_model::motion::buttons::IconMotion;
use playhead_model::settings::RepeatMode;

use super::now_playing::player_button;
use super::play_button::play_button;
use super::volume::VolumeScrubber;
use crate::stores::PlaybackStore;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::Icon;
use crate::window::no_drag;

#[derive(IntoElement)]
pub struct Transport {
    pub info: String,
    pub has_track: bool,
    pub playing: bool,
    pub loading: bool,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub limiter: bool,
    pub boost: bool,
    pub volume: f64,
    pub muted: bool,
    pub playback: Entity<PlaybackStore>,
}

fn act(
    playback: &Entity<PlaybackStore>,
    f: impl Fn(&mut PlaybackStore, &mut gpui_kit::Context<PlaybackStore>) + 'static,
) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
    let playback = playback.clone();
    move |_, _, cx| playback.update(cx, |playback, cx| f(playback, cx))
}

impl Transport {
    fn play_button(&self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let enabled = self.has_track && !self.loading;
        let toggle = act(&self.playback, |playback, cx| playback.toggle(cx));
        play_button(self.playing, enabled, toggle, window, cx)
    }

    fn controls(&self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let enabled = self.has_track && !self.loading;
        let repeat_title = match self.repeat {
            RepeatMode::One => "Repeat one",
            RepeatMode::All => "Repeat all",
            RepeatMode::Off => "Repeat",
        };
        let repeat_one = self.repeat == RepeatMode::One;
        no_drag(div())
            .flex()
            .items_center()
            .justify_center()
            .gap(px(12.0))
            .child(
                player_button(
                    "shuffle",
                    Icon::Shuffle,
                    self.shuffle,
                    if self.shuffle {
                        "Shuffle on"
                    } else {
                        "Shuffle"
                    },
                )
                .icon_size(20.0)
                .halo(IconMotion::Shrink)
                .on_click(act(&self.playback, |playback, cx| {
                    playback.toggle_shuffle(cx)
                })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        player_button("previous", Icon::SkipBackFilled, false, "Previous")
                            .icon_size(16.0)
                            .halo(IconMotion::Previous)
                            .disabled(!enabled)
                            .on_click(act(&self.playback, |playback, cx| playback.step(-1, cx))),
                    )
                    .child(self.play_button(window, cx))
                    .child(
                        player_button("next", Icon::SkipForwardFilled, false, "Next")
                            .icon_size(16.0)
                            .halo(IconMotion::Next)
                            .disabled(!enabled)
                            .on_click(act(&self.playback, |playback, cx| playback.step(1, cx))),
                    ),
            )
            .child(
                div()
                    .relative()
                    .child(
                        player_button(
                            "repeat",
                            Icon::Repeat,
                            self.repeat != RepeatMode::Off,
                            repeat_title,
                        )
                        .icon_size(20.0)
                        .halo(IconMotion::Shrink)
                        .on_click(act(&self.playback, |playback, cx| {
                            playback.cycle_repeat(cx)
                        })),
                    )
                    .when(repeat_one, |button| {
                        button.child(
                            div()
                                .absolute()
                                .top(px(4.0))
                                .right(px(4.0))
                                .flex()
                                .size(px(12.0))
                                .items_center()
                                .justify_center()
                                .rounded(px(theme::RADIUS_FULL))
                                .bg(theme::ink())
                                .text_size(px(8.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::on_ink())
                                .child("1"),
                        )
                    }),
            )
    }
}

impl RenderOnce for Transport {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let max = if self.boost { 2.0 } else { 1.0 };
        let limiter = (self.boost || self.limiter).then(|| {
            let (border, bg, text) = if self.limiter {
                theme::limiter_active()
            } else {
                (
                    theme::hairline(),
                    theme::alpha(theme::ink(), 0.0),
                    theme::faint(),
                )
            };
            div()
                .rounded(px(theme::RADIUS_XS))
                .border_1()
                .border_color(border)
                .bg(bg)
                .px(px(4.0))
                .py(px(2.0))
                .font_family(theme::mono_family())
                .text_size(px(10.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(text)
                .child("LIM")
        });
        div()
            .flex()
            .items_center()
            .py(px(theme::SPACE_2))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .pr(px(theme::SPACE_6))
                    .truncate()
                    .text_style(TextStyle::Caption)
                    .text_color(theme::muted())
                    .child(self.info.clone()),
            )
            .child(self.controls(window, cx))
            .child(
                no_drag(div())
                    .flex()
                    .flex_1()
                    .justify_end()
                    .items_center()
                    .gap(px(8.0))
                    .children(limiter)
                    .child(VolumeScrubber {
                        volume: self.volume,
                        max,
                        muted: self.muted,
                        playback: self.playback.clone(),
                    }),
            )
    }
}
