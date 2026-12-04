//! The sleep timer's button, up by the heart: the moon, the minutes left beside it, and its
//! menu (right edges lined up, 8 px under the button).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::{
    div, px, App, Bounds, Entity, IntoElement, ParentElement, Pixels, RenderOnce, Styled, Window,
};
use playhead_model::motion::buttons::IconMotion;
use playhead_model::sleep::{self, SleepTimer};

use crate::stores::PlaybackStore;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::Icon;
use crate::widgets::menu::{self, Align, MenuItem, MenuMotion, MenuSpec, Placement};
use crate::widgets::IconButton;

const ICON: f32 = 18.0;

#[derive(IntoElement)]
pub struct SleepButton {
    pub sleep: Option<SleepTimer>,
    pub playback: Entity<PlaybackStore>,
}

impl RenderOnce for SleepButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = Instant::now();
        let remaining = self.sleep.and_then(|timer| timer.remaining_minutes(now));
        let open = menu::is_open(SLEEP_MENU, cx);
        let trigger = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let probe = trigger.clone();
        let (playback, current) = (self.playback.clone(), self.sleep);
        let button = IconButton::new("sleep-timer", Icon::Moon)
            .halo(IconMotion::Default)
            .size(super::now_playing::TOOL_BUTTON)
            .icon_size(ICON)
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
                            .ml(px(-theme::SPACE_2))
                            .text_style(TextStyle::Caption)
                            .text_color(theme::ink())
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
