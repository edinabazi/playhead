//! The sleep timer's button, up by the heart: the moon, the minutes left beside it, and its
//! menu (right edges lined up, 8 px under the button).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::{
    div, prelude::*, px, App, Bounds, Entity, FontWeight, IntoElement, ParentElement, Pixels,
    RenderOnce, Styled, Window,
};
use playhead_model::motion::buttons::IconMotion;
use playhead_model::sleep::{self, SleepTimer};

use crate::stores::PlaybackStore;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::{icon, Icon};
use crate::widgets::menu::{self, Align, MenuItem, MenuMotion, MenuSpec, Placement};
use crate::widgets::tooltip::{self, Side};
use crate::widgets::IconButton;
use crate::window::no_drag;

const ICON: f32 = 18.0;
const PILL_HEIGHT: f32 = 30.0;
const PILL_PAD_X: f32 = 10.0;
const PILL_BG_ALPHA: f32 = 0.10;
const PILL_HOVER_ALPHA: f32 = 0.16;

#[derive(IntoElement)]
pub struct SleepButton {
    pub sleep: Option<SleepTimer>,
    pub playback: Entity<PlaybackStore>,
}

impl RenderOnce for SleepButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = Instant::now();
        let remaining = self.sleep.and_then(|timer| timer.remaining_minutes(now));
        let open = menu::is_open(SLEEP_MENU, cx);
        let trigger = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let probe = trigger.clone();
        let (playback, current) = (self.playback.clone(), self.sleep);
        let toggle = move |window: &mut Window, cx: &mut App| {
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
        };
        let control = if let Some(minutes) = remaining {
            let mut pill = no_drag(div().id("sleep-timer"))
                .flex()
                .flex_none()
                .h(px(PILL_HEIGHT))
                .px(px(PILL_PAD_X))
                .items_center()
                .gap(px(theme::SPACE_2 + 2.0))
                .rounded_full()
                .bg(theme::alpha(theme::brand(), PILL_BG_ALPHA))
                .hover(|style| style.bg(theme::alpha(theme::brand(), PILL_HOVER_ALPHA)))
                .child(icon(Icon::Moon, ICON - 2.0, theme::brand()))
                .child(
                    div()
                        .text_style(TextStyle::Caption)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::brand())
                        .child(format!("{minutes}m")),
                )
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    toggle(window, cx);
                });
            if !open {
                pill = tooltip::tooltip(
                    pill,
                    sleep::label(self.sleep, now),
                    (Side::Bottom, 8.0),
                    false,
                    window,
                    cx,
                );
            }
            pill.into_any_element()
        } else {
            let button = IconButton::new("sleep-timer", Icon::Moon)
                .halo(IconMotion::Default)
                .size(super::now_playing::TOOL_BUTTON)
                .icon_size(ICON)
                .active(self.sleep.is_some())
                .on_click(move |_, window, cx| toggle(window, cx));
            // The tooltip sits below the button, where the open menu is.
            let button = if open {
                button
            } else {
                button.tooltip(sleep::label(self.sleep, now))
            };
            button.into_any_element()
        };
        div()
            .on_children_prepainted(move |children, _, _| {
                if let Some(first) = children.first() {
                    probe.set(*first);
                }
            })
            .flex_none()
            .child(control)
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
