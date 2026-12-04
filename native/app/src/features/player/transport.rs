//! The player's bottom row: the track info line, shuffle / previous / play / next / repeat, the
//! sleep timer, the limiter badge and the volume scrubber.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::{
    div, prelude::*, px, App, Bounds, Entity, FontWeight, IntoElement, ParentElement, Pixels,
    RenderOnce, Styled, Window,
};
use playhead_model::settings::RepeatMode;
use playhead_model::sleep::{self, SleepTimer};

use super::now_playing::player_button;
use super::volume::VolumeScrubber;
use crate::stores::PlaybackStore;
use crate::theme;
use crate::widgets::icon::{icon, Icon};
use crate::widgets::menu::{self, Align, MenuItem, MenuMotion, MenuSpec, Placement};
use crate::widgets::IconButton;
use crate::window::no_drag;

#[derive(IntoElement)]
pub struct Transport {
    pub info: String,
    pub has_track: bool,
    pub playing: bool,
    pub loading: bool,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub sleep: Option<SleepTimer>,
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
    fn play_button(&self) -> impl IntoElement {
        let enabled = self.has_track && !self.loading;
        div()
            .id("play")
            .flex()
            .flex_none()
            .size(px(48.0))
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(gpui_kit::white())
            .when(!enabled, |button| button.opacity(0.5))
            .when(enabled, |button| button.hover(|s| s.shadow_lg()))
            .child(
                div()
                    .when(!self.playing, |icon| icon.ml(px(1.0)))
                    .child(icon(
                        if self.playing {
                            Icon::PauseFilled
                        } else {
                            Icon::PlayFilled
                        },
                        24.0,
                        gpui_kit::black(),
                    )),
            )
            .tooltip({
                let label = if self.playing { "Pause" } else { "Play" };
                move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(label).build(window, cx)
                }
            })
            .on_click(act(&self.playback, |playback, cx| playback.toggle(cx)))
    }

    fn controls(&self) -> impl IntoElement {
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
                            .disabled(!enabled)
                            .on_click(act(&self.playback, |playback, cx| playback.step(-1, cx))),
                    )
                    .child(self.play_button())
                    .child(
                        player_button("next", Icon::SkipForwardFilled, false, "Next")
                            .icon_size(16.0)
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
                                .rounded_full()
                                .bg(theme::primary())
                                .text_size(px(8.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(gpui_kit::black())
                                .child("1"),
                        )
                    }),
            )
    }

    /// `SleepTimerButton`: the moon, the minutes left beside it, and its menu (`w-52`, right
    /// edges lined up, 8 px under the button and its label).
    fn sleep_button(&self, cx: &App) -> impl IntoElement {
        let now = Instant::now();
        let remaining = self.sleep.and_then(|timer| timer.remaining_minutes(now));
        let open = menu::is_open(SLEEP_MENU, cx);
        let trigger = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let probe = trigger.clone();
        let (playback, current) = (self.playback.clone(), self.sleep);
        let button = IconButton::new("sleep-timer", Icon::Moon)
            .plain()
            .size(36.0)
            .icon_size(18.0)
            .active(self.sleep.is_some())
            .on_click(move |_, window, cx| {
                let playback = playback.clone();
                let placement = Placement::Below {
                    trigger: trigger.get(),
                    align: Align::Right,
                    gap: 8.0,
                };
                menu::toggle(
                    SLEEP_MENU,
                    placement,
                    MenuMotion::Sleep,
                    move |_| sleep_menu(&playback, current),
                    window,
                    cx,
                );
            });
        // The tooltip sits below the button, where the open menu is.
        let button = if open {
            button
        } else {
            button.tooltip(sleep::label(self.sleep, now))
        };
        div()
            .on_children_prepainted(move |children, _, _| {
                if let Some(first) = children.first() {
                    probe.set(*first);
                }
            })
            .flex_none()
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(button)
                    .children(remaining.map(|minutes| {
                        div()
                            .ml(px(-4.0))
                            .text_size(px(theme::TEXT_XS))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::primary())
                            .child(format!("{minutes}m"))
                    })),
            )
    }
}

const SLEEP_MENU: &str = "sleep-timer";

/// An item that sets the timer, counting minutes from when it is chosen.
fn set_timer(
    playback: &Entity<PlaybackStore>,
    icon: Icon,
    label: String,
    timer: impl Fn() -> Option<SleepTimer> + 'static,
) -> MenuItem {
    let playback = playback.clone();
    MenuItem::new(icon, label).on_select(move |_, cx| {
        playback.update(cx, |playback, cx| playback.set_sleep_timer(timer(), cx))
    })
}

fn sleep_menu(playback: &Entity<PlaybackStore>, current: Option<SleepTimer>) -> MenuSpec {
    let mut menu = MenuSpec::new(208.0).items(sleep::MINUTE_OPTIONS.iter().map(|&minutes| {
        set_timer(
            playback,
            Icon::Clock,
            format!("{minutes} minutes"),
            move || Some(SleepTimer::minutes(minutes, Instant::now())),
        )
    }));
    menu = menu.item(
        set_timer(playback, Icon::SkipForward, "End of track".into(), || {
            Some(SleepTimer::EndOfTrack)
        })
        .checked(current == Some(SleepTimer::EndOfTrack)),
    );
    if current.is_some() {
        menu = menu
            .separator()
            .item(set_timer(playback, Icon::X, "Turn off".into(), || None));
    }
    menu
}

impl RenderOnce for Transport {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let max = if self.boost { 2.0 } else { 1.0 };
        let limiter = (self.boost || self.limiter).then(|| {
            let (border, bg, text) = if self.limiter {
                theme::limiter_active()
            } else {
                (
                    theme::white(0.10),
                    theme::white(0.0),
                    theme::text_secondary().opacity(0.6),
                )
            };
            div()
                .rounded(px(4.0))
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
            .py(px(4.0))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .pr(px(16.0))
                    .truncate()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::text_secondary())
                    .child(self.info.clone()),
            )
            .child(self.controls())
            .child(
                no_drag(div())
                    .flex()
                    .flex_1()
                    .justify_end()
                    .items_center()
                    .gap(px(8.0))
                    .child(self.sleep_button(cx))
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
