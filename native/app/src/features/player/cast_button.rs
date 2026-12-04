//! Network output / cast picker button (`Icon::RadioTower`) next to the volume scrubber: lists
//! local playback ("This Computer") plus discovered DLNA / UPnP and AirPlay speakers on the LAN.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    div, App, Bounds, Entity, IntoElement, ParentElement, Pixels, RenderOnce, Styled, Window,
};
use playhead_model::motion::buttons::IconMotion;

use crate::stores::PlaybackStore;
use crate::widgets::icon::Icon;
use crate::widgets::menu::{self, Align, MenuItem, MenuMotion, MenuSpec, Placement};
use crate::widgets::IconButton;

const CAST_MENU: &str = "cast-output";
const ICON_SIZE: f32 = 16.0;

#[derive(IntoElement)]
pub struct CastButton {
    pub playback: Entity<PlaybackStore>,
}

impl RenderOnce for CastButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = menu::is_open(CAST_MENU, cx);
        let active_name = self
            .playback
            .read(cx)
            .active_cast_device()
            .map(|d| d.name().to_string());
        let trigger = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let probe = trigger.clone();
        let playback = self.playback.clone();

        let button = IconButton::new("cast-output", Icon::RadioTower)
            .halo(IconMotion::Default)
            .size(super::now_playing::TOOL_BUTTON)
            .icon_size(ICON_SIZE)
            .active(active_name.is_some())
            .on_click(move |_, window, cx| {
                // Trigger a fresh LAN scan when opening the menu if none is already running.
                if playback.read(cx).cast_devices().is_empty() {
                    playback.update(cx, |p, cx| p.discover_cast_devices(cx));
                }
                let playback_for_menu = playback.clone();
                let placement = Placement::Below {
                    trigger: trigger.get(),
                    align: Align::Right,
                    gap: 8.0,
                };
                menu::toggle(
                    CAST_MENU,
                    placement,
                    MenuMotion::Sleep,
                    move |cx| cast_menu(&playback_for_menu, cx),
                    window,
                    cx,
                );
            });

        let button = if open {
            button
        } else {
            let tip = match active_name {
                Some(name) => format!("Casting to {name}"),
                None => "Network speakers (DLNA / AirPlay)".into(),
            };
            button.tooltip(tip)
        };

        div()
            .on_children_prepainted(move |children, _, _| {
                if let Some(first) = children.first() {
                    probe.set(*first);
                }
            })
            .flex_none()
            .child(button)
    }
}

fn cast_menu(playback: &Entity<PlaybackStore>, cx: &App) -> MenuSpec {
    let state = playback.read(cx);
    let active_id = state.active_cast_device().map(|d| d.id().to_string());
    let devices = state.cast_devices().to_vec();
    let discovering = state.is_discovering_cast();

    let local_playback = playback.clone();
    let mut menu = MenuSpec::new(240.0).item(
        MenuItem::new(Icon::Monitor, "This Computer")
            .checked(active_id.is_none())
            .on_select(move |_, cx| {
                local_playback.update(cx, |p, cx| p.select_cast_device(None, cx));
            }),
    );

    if !devices.is_empty() {
        menu = menu.separator();
        for device in devices {
            let selected = active_id.as_deref() == Some(device.id());
            let label = format!("{} · {}", device.name(), device.protocol().label());
            let p = playback.clone();
            let chosen = device.clone();
            menu = menu.item(
                MenuItem::new(Icon::RadioTower, label)
                    .checked(selected)
                    .on_select(move |_, cx| {
                        p.update(cx, |store, cx| {
                            store.select_cast_device(Some(chosen.clone()), cx)
                        });
                    }),
            );
        }
    }

    let scan_playback = playback.clone();
    let scan_label = if discovering {
        "Scanning network…"
    } else {
        "Scan network…"
    };
    menu.separator()
        .item(MenuItem::new(Icon::RefreshCw, scan_label).on_select(move |_, cx| {
            scan_playback.update(cx, |p, cx| p.discover_cast_devices(cx));
        }))
}
