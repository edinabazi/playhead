//! Network output / cast picker button (`Icon::RadioTower`) in the player's top row: lists
//! local playback ("This Computer") plus discovered DLNA / UPnP and AirPlay speakers on the LAN.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    div, App, Bounds, Entity, IntoElement, ParentElement, Pixels, RenderOnce, Styled, Window,
};
use playhead_model::motion::buttons::IconMotion;

use crate::platform::airplay;
use crate::stores::PlaybackStore;
use crate::widgets::icon::Icon;
use crate::widgets::menu::{self, Align, MenuItem, MenuMotion, MenuSpec, Placement};
use crate::widgets::IconButton;

const CAST_MENU: &str = "cast-output";

#[derive(IntoElement)]
pub struct CastButton {
    pub playback: Entity<PlaybackStore>,
}

impl RenderOnce for CastButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = menu::is_open(CAST_MENU, cx);
        let active_label = self.playback.read(cx).active_cast_label();
        let trigger = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let probe = trigger.clone();
        let playback = self.playback.clone();

        let button = IconButton::new("cast-output", Icon::RadioTower)
            .halo(IconMotion::Default)
            .size(super::now_playing::TOOL_BUTTON)
            .icon_size(super::now_playing::TOOL_ICON)
            .active(active_label.is_some())
            .on_click(move |_, window, cx| {
                // Refresh local hardware outputs and scan LAN for DLNA speakers if not yet scanned.
                playback.update(cx, |p, cx| {
                    p.refresh_output_devices(cx);
                    if p.cast_devices().is_empty() {
                        p.discover_cast_devices(cx);
                    }
                });
                let anchor = trigger.get();
                let playback_for_menu = playback.clone();
                let placement = Placement::Below {
                    trigger: anchor,
                    align: Align::Right,
                    gap: 8.0,
                };
                menu::toggle(
                    CAST_MENU,
                    placement,
                    MenuMotion::Sleep,
                    move |cx| cast_menu(&playback_for_menu, anchor, cx),
                    window,
                    cx,
                );
            });

        let button = if open {
            button
        } else {
            let tip = match active_label {
                Some(name) if name == "AirPlay" => "Playing via AirPlay".into(),
                Some(name) => format!("Casting to {name}"),
                None => "Audio output (AirPlay / DLNA)".into(),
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

fn cast_menu(playback: &Entity<PlaybackStore>, anchor: Bounds<Pixels>, cx: &App) -> MenuSpec {
    let state = playback.read(cx);
    let airplay_active = state.is_airplay_active();
    let active_id = state.active_cast_device().map(|d| d.id().to_string());
    let selected_output = state.selected_output_device().map(str::to_string);
    let local_outputs: Vec<_> = state
        .output_devices()
        .iter()
        .filter(|d| !d.name.eq_ignore_ascii_case("AirPlay"))
        .cloned()
        .collect();
    let devices = state.cast_devices().to_vec();
    let discovering = state.is_discovering_cast();
    let local_active = !airplay_active && active_id.is_none();

    let default_playback = playback.clone();
    let mut menu = MenuSpec::new(260.0).item(
        MenuItem::new(Icon::Monitor, "System Default")
            .checked(local_active && selected_output.is_none())
            .on_select(move |_, cx| {
                default_playback.update(cx, |p, cx| p.select_output_device(None, cx));
            }),
    );

    for out in local_outputs {
        let checked = local_active && selected_output.as_deref() == Some(out.name.as_str());
        let p = playback.clone();
        let name = out.name.clone();
        let label = if out.is_default {
            format!("{} (Default)", out.name)
        } else {
            out.name
        };
        menu = menu.item(
            MenuItem::new(Icon::Volume2, label)
                .checked(checked)
                .on_select(move |_, cx| {
                    p.update(cx, |store, cx| {
                        store.select_output_device(Some(name.clone()), cx)
                    });
                }),
        );
    }

    if airplay::is_supported() {
        let ap_playback = playback.clone();
        menu = menu.separator().item(
            MenuItem::new(Icon::RadioTower, "AirPlay…")
                .checked(airplay_active)
                .on_select(move |_, cx| {
                    ap_playback.update(cx, |p, cx| p.activate_native_airplay(anchor, cx));
                }),
        );
    }

    if !devices.is_empty() {
        if !airplay::is_supported() {
            menu = menu.separator();
        }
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
    menu.separator()
        .item(scan_item(discovering).on_select(move |_, cx| {
            scan_playback.update(cx, |p, cx| p.discover_cast_devices(cx));
        }))
}

fn scan_item(discovering: bool) -> MenuItem {
    let label = if discovering {
        "Scanning network…"
    } else {
        "Scan network…"
    };
    MenuItem::new(Icon::RefreshCw, label)
        .keep_open()
        .disabled(discovering)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanning_keeps_the_output_picker_open_and_prevents_repeat_requests() {
        let scan = scan_item(false);
        assert!(scan.keep_open);
        assert!(!scan.disabled);
        assert_eq!(scan.label.as_ref(), "Scan network…");

        let scanning = scan_item(true);
        assert!(scanning.keep_open);
        assert!(scanning.disabled);
        assert_eq!(scanning.label.as_ref(), "Scanning network…");
    }
}
