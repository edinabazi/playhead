//! General: how Playhead starts and keeps running, and what it shares. Updates are checked by
//! hand from the Playhead menu until there is an updater to set up here.

use gpui_kit::{App, Context, IntoElement, Window};

use super::toggle;
use crate::features::settings::dialog::SettingsDialog;
use crate::features::settings::rows::{row, section, switch, text, Item, Section};
use crate::platform::login_item::LoginItem;
use crate::stores::updater::{UpdateStatus, CURRENT_VERSION};
use crate::widgets::{Button, ButtonVariant};

pub fn sections(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Vec<Section> {
    let settings = this.saved(cx).clone();
    let general = &settings.general;
    let mut running = Vec::new();
    if let Some(item) = open_at_login(this.login_item, cx) {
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
    if crate::window::native::can_float() {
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
    }
    let updater = this.updater.clone();
    let update_status = updater.read(cx).status().clone();
    let (status_desc, action_btn) = match update_status {
        UpdateStatus::Idle => {
            let store = updater.clone();
            (
                format!("Version {CURRENT_VERSION}"),
                Button::new("check-updates", "Check now")
                    .variant(ButtonVariant::Secondary)
                    .on_click(move |_, _, cx| store.update(cx, |u, cx| u.check_now(true, cx))),
            )
        }
        UpdateStatus::Checking => (
            format!("Checking for updates… (v{CURRENT_VERSION})"),
            Button::new("check-updates", "Checking…")
                .variant(ButtonVariant::Secondary)
                .disabled(true),
        ),
        UpdateStatus::Downloading { version, progress } => (
            format!("Downloading Playhead v{version} ({progress}%)"),
            Button::new("check-updates", format!("{progress}%"))
                .variant(ButtonVariant::Secondary)
                .disabled(true),
        ),
        UpdateStatus::Ready { info, file } => {
            let store = updater.clone();
            let label = if file.is_some() {
                "Restart to update"
            } else {
                "Download"
            };
            (
                format!("Playhead v{} is ready", info.version),
                Button::new("install-update", label)
                    .variant(ButtonVariant::Primary)
                    .on_click(move |_, _, cx| store.update(cx, |u, cx| u.install_or_open(cx))),
            )
        }
        UpdateStatus::Error(err) => {
            let store = updater.clone();
            (
                err,
                Button::new("retry-updates", "Try again")
                    .variant(ButtonVariant::Secondary)
                    .on_click(move |_, _, cx| store.update(cx, |u, cx| u.check_now(true, cx))),
            )
        }
    };
    let update_row = Item::new(
        "Playhead",
        &status_desc,
        row(
            text("Playhead", status_desc.clone()),
            Some(action_btn.into_any_element()),
        ),
    )
    .also("update version check download install");

    vec![
        section("Running", running),
        section(
            "Updates",
            vec![
                update_row,
                switch(
                    "beta-updates",
                    "Receive beta updates",
                    "Try pre-release builds early. Windows and Linux builds are still being tested",
                    general.beta_updates,
                    toggle(cx, |s, on| s.general.beta_updates = on),
                )
                .also("beta prerelease channel updates"),
                Item::new(
                    "Report a bug",
                    "Spotted something off? Every report gets 1.0 stable sooner",
                    row(
                        text(
                            "Report a bug",
                            "Spotted something off? Every report gets 1.0 stable sooner",
                        ),
                        Some(
                            Button::new("report-bug", "Report a bug")
                                .variant(ButtonVariant::Secondary)
                                .on_click(|_, _, cx| crate::platform::bug_report::open(cx))
                                .into_any_element(),
                        ),
                    ),
                )
                .also("bug issue feedback github beta problem"),
            ],
        ),
        section(
            "Privacy",
            vec![switch(
                "telemetry",
                "Share anonymous usage",
                "App opens and feature use. Nothing from your library",
                settings.telemetry.enabled,
                {
                    let entity = cx.entity();
                    let was_enabled = settings.telemetry.enabled;
                    let library = this.library.clone();
                    move |on: &bool, _: &mut Window, cx: &mut App| {
                        let on = *on;
                        entity.update(cx, |this, cx| {
                            this.set(cx, |settings| settings.telemetry.enabled = on)
                        });
                        if on && !was_enabled {
                            crate::telemetry::track(
                                &library,
                                "telemetry_enabled",
                                Default::default(),
                                cx,
                            );
                        }
                    }
                },
            )
            .also("telemetry analytics")],
        ),
    ]
}

/// The system keeps this one (`login_item`), so the switch shows its last answer rather than a
/// stored setting. A development build isn't an installed app, so it has none.
fn open_at_login(status: LoginItem, cx: &mut Context<SettingsDialog>) -> Option<Item> {
    if status == LoginItem::Unavailable {
        return None;
    }
    let description = if status == LoginItem::NeedsApproval {
        "Allow Playhead in System Settings › Login Items"
    } else if cfg!(target_os = "macos") {
        "Starts with your Mac, in the background"
    } else {
        "Starts when you sign in"
    };
    let entity = cx.entity();
    Some(
        switch(
            "open-at-login",
            "Open at login",
            description,
            status != LoginItem::Off,
            move |on: &bool, _: &mut Window, cx: &mut App| {
                let on = *on;
                entity.update(cx, |_, cx| SettingsDialog::ask_login_item(Some(on), cx));
            },
        )
        .also("startup launch boot"),
    )
}
