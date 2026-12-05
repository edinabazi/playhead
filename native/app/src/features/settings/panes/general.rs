//! General: how Playhead starts and keeps running, and what it shares. Updates are checked by
//! hand from the Playhead menu until there is an updater to set up here.

use gpui_kit::{App, Context, Window};

use super::toggle;
use crate::features::settings::dialog::SettingsDialog;
use crate::features::settings::rows::{section, switch, Item, Section};
use crate::platform::login_item::{self, LoginItem};

pub fn sections(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Vec<Section> {
    let settings = this.saved(cx).clone();
    let general = &settings.general;
    let mut running = Vec::new();
    if let Some(item) = open_at_login(cx) {
        running.push(item);
    }
    if cfg!(target_os = "macos") {
        running.push(
            switch(
                "menu-bar-icon",
                "Show in the menu bar",
                "What's playing, with play and skip, beside the clock",
                general.menu_bar_icon,
                toggle(cx, |s, on| s.general.menu_bar_icon = on),
            )
            .also("status item tray"),
        );
    }
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        running.push(
            switch(
                "keep-playing-on-close",
                "Keep playing when the window closes",
                "Off quits Playhead when you close its window",
                general.keep_playing_on_close,
                toggle(cx, |s, on| s.general.keep_playing_on_close = on),
            )
            .also("background quit close"),
        );
    }
    running.push(
        switch(
            "mini-player-on-top",
            "Mini player on top",
            "Keeps the mini player above other windows",
            general.mini_player_on_top,
            toggle(cx, |s, on| s.general.mini_player_on_top = on),
        )
        .also("float always"),
    );
    vec![
        section("Running", running),
        section(
            "Privacy",
            vec![switch(
                "telemetry",
                "Share anonymous usage",
                "App opens and feature use. Nothing from your library",
                settings.telemetry.enabled,
                toggle(cx, |s, on| s.telemetry.enabled = on),
            )
            .also("telemetry analytics")],
        ),
    ]
}

/// macOS keeps this one (System Settings › Login Items), so the switch asks it rather than a
/// stored setting. A development build isn't an installed app, so it has none.
fn open_at_login(cx: &mut Context<SettingsDialog>) -> Option<Item> {
    let status = login_item::status();
    if status == LoginItem::Unavailable {
        return None;
    }
    let description = if status == LoginItem::NeedsApproval {
        "Allow Playhead in System Settings › Login Items"
    } else {
        "Starts with your Mac, in the background"
    };
    let entity = cx.entity();
    Some(
        switch(
            "open-at-login",
            "Open at login",
            description,
            status != LoginItem::Off,
            move |on: &bool, _: &mut Window, cx: &mut App| {
                if !login_item::set(*on) {
                    log::warn!("macOS refused to change Playhead's login item");
                }
                entity.update(cx, |_, cx| cx.notify());
            },
        )
        .also("startup launch boot"),
    )
}
