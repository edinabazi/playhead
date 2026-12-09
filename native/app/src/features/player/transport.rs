//! The player's bottom row: the track info line, shuffle / previous / play / next / repeat, the
//! limiter badge and the volume scrubber.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    canvas, div, prelude::*, px, App, ClickEvent, Entity, FontWeight, IntoElement, ParentElement,
    Pixels, RenderOnce, Styled, Window,
};
use playhead_model::format::InfoPart;
use playhead_model::motion::buttons::IconMotion;
use playhead_model::settings::RepeatMode;

use super::info_line;
use super::now_playing::player_button;
use super::play_button::play_button;
use super::volume::VolumeScrubber;
use crate::stores::PlaybackStore;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::Icon;
use crate::window::no_drag;

/// Previous and next are smaller than the shuffle and repeat icons beside them.
const SKIP_ICON: f32 = 16.0;
const MODE_ICON: f32 = 20.0;
/// The "1" badge on repeat-one, in the button's top-right corner.
const BADGE: f32 = 12.0;
const BADGE_TEXT: f32 = 8.0;
/// The LIM badge's type size.
const LIMITER_TEXT: f32 = 10.0;
/// While the limiter works its ring is danger at this alpha.
const LIMITER_RING_ALPHA: f32 = 0.6;

pub type InfoClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Transport {
    pub info: Vec<InfoPart>,
    pub has_track: bool,
    pub playing: bool,
    pub loading: bool,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub limiter: bool,
    pub boost: bool,
    pub volume: f64,
    pub muted: bool,
    pub compact: bool,
    pub on_info_click: Option<InfoClickHandler>,
    pub info_slot_width: Rc<Cell<Pixels>>,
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
        let control_gap = if self.compact {
            theme::SPACE_2
        } else {
            theme::SPACE_5
        };
        no_drag(div())
            .flex()
            .items_center()
            .justify_center()
            .gap(px(control_gap))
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
                .icon_size(MODE_ICON)
                .halo(IconMotion::Shrink)
                .on_click(act(&self.playback, |playback, cx| {
                    playback.toggle_shuffle(cx)
                })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::SPACE_2 + theme::SPACE_1))
                    .child(
                        player_button("previous", Icon::SkipBackFilled, false, "Previous")
                            .icon_size(SKIP_ICON)
                            .halo(IconMotion::Previous)
                            .disabled(!enabled)
                            .on_click(act(&self.playback, |playback, cx| playback.step(-1, cx))),
                    )
                    .child(self.play_button(window, cx))
                    .child(
                        player_button("next", Icon::SkipForwardFilled, false, "Next")
                            .icon_size(SKIP_ICON)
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
                        .icon_size(MODE_ICON)
                        .halo(IconMotion::Shrink)
                        .on_click(act(&self.playback, |playback, cx| {
                            playback.cycle_repeat(cx)
                        })),
                    )
                    .when(repeat_one, |button| {
                        button.child(
                            div()
                                .absolute()
                                .top(px(theme::SPACE_2))
                                .right(px(theme::SPACE_2))
                                .flex()
                                .size(px(BADGE))
                                .items_center()
                                .justify_center()
                                .rounded(px(theme::RADIUS_FULL))
                                .bg(theme::brand())
                                .text_size(px(BADGE_TEXT))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::on_brand())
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
                let danger = theme::danger();
                (
                    theme::alpha(danger, LIMITER_RING_ALPHA),
                    theme::alpha(danger, 0.0),
                    danger,
                )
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
                .px(px(theme::SPACE_2))
                .py(px(theme::SPACE_1))
                .font_family(theme::mono_family())
                .text_size(px(LIMITER_TEXT))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(text)
                .child("LIM")
        });
        let right = no_drag(div())
            .flex()
            .when(!self.compact, |el| el.flex_1())
            .justify_end()
            .items_center()
            .gap(px(theme::SPACE_3))
            .children(limiter)
            .child(VolumeScrubber {
                volume: self.volume,
                max,
                muted: self.muted,
                playback: self.playback.clone(),
            });
        if self.compact {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(theme::SPACE_3))
                .child(self.controls(window, cx))
                .child(right)
        } else {
            let clickable = self.has_track && !self.info.is_empty() && self.on_info_click.is_some();
            let on_click = self.on_info_click.clone();
            let slot_width = self.info_slot_width.get();
            let measure_slot = self.info_slot_width.clone();
            let fitted_text = info_line::fit(&self.info, slot_width, window);
            div()
                .flex()
                .items_center()
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .mr(px(theme::SPACE_6))
                        .child(
                            canvas(
                                move |bounds, window, _| {
                                    let next = bounds.size.width;
                                    if (f32::from(next) - f32::from(measure_slot.get())).abs() > 0.5
                                    {
                                        measure_slot.set(next);
                                        // `refresh` does nothing while a frame is being
                                        // drawn; this fits the text to the new width next frame.
                                        window.request_animation_frame();
                                    }
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .size_full(),
                        )
                        .when(!fitted_text.is_empty(), |slot| {
                            slot.child(
                                no_drag(div())
                                    .id("transport-track-info")
                                    .max_w_full()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_style(TextStyle::Caption)
                                    .text_color(theme::muted())
                                    .when(clickable, |el| {
                                        el.cursor_pointer()
                                            .hover(|s| s.text_color(theme::ink()))
                                            .on_click(move |event, window, cx| {
                                                if let Some(cb) = &on_click {
                                                    cb(event, window, cx);
                                                }
                                            })
                                    })
                                    .child(fitted_text),
                            )
                        }),
                )
                .child(self.controls(window, cx))
                .child(right)
        }
    }
}
