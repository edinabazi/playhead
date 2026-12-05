//! Accounts: Last.fm, SoundCloud and Discord, each signed in or out here.

use gpui_kit::{
    div, prelude::*, px, AnyElement, Context, Entity, IntoElement, MouseButton, ParentElement,
    Styled,
};
use playhead_model::settings::AppSettings;

use super::toggle;
use crate::features::settings::dialog::SettingsDialog;
use crate::features::settings::rows::{row, section, switch, text, Item, Section};
use crate::stores::IntegrationsStore;
use crate::theme;
use crate::widgets::field::Field;
use crate::widgets::{Button, ButtonVariant};

/// The account row: its state and the buttons that change it.
fn account(name: &str, description: String, controls: impl IntoElement) -> Item {
    Item::new(
        "Account",
        &description,
        row(
            text("Account", description.clone()),
            Some(controls.into_any_element()),
        ),
    )
    .also(&format!("{name} sign in connect disconnect"))
}

fn buttons(children: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(theme::SPACE_2))
        .children(children)
        .into_any_element()
}

fn connected_as(username: Option<&str>, fallback: &str) -> String {
    match username.filter(|s| !s.is_empty()) {
        Some(user) => format!("Connected as {user}"),
        None => fallback.to_string(),
    }
}

fn lastfm(store: &Entity<IntegrationsStore>, cx: &mut Context<SettingsDialog>) -> Item {
    let (status, busy) = {
        let read = store.read(cx);
        (read.lastfm().clone(), read.lastfm_busy())
    };
    if status.connected {
        let mut description = connected_as(status.username.as_deref(), "Connected");
        if status.queued_actions > 0 {
            description.push_str(&format!(" · {} queued", status.queued_actions));
        }
        let store = store.clone();
        let disconnect = Button::new("lastfm-disconnect", "Disconnect")
            .variant(ButtonVariant::Secondary)
            .disabled(busy)
            .on_click(move |_, _, cx| store.update(cx, |s, cx| s.disconnect_lastfm(cx)));
        return account("last.fm lastfm", description, disconnect);
    }
    if status.pending_auth {
        let description = status.last_error.clone().unwrap_or_else(|| {
            "Approve Playhead in your browser, then click Finish connecting.".into()
        });
        let (cancel_store, finish_store) = (store.clone(), store.clone());
        let controls = buttons(vec![
            Button::new("lastfm-cancel", "Cancel")
                .variant(ButtonVariant::Ghost)
                .disabled(busy)
                .on_click(move |_, _, cx| cancel_store.update(cx, |s, cx| s.cancel_lastfm_auth(cx)))
                .into_any_element(),
            Button::new(
                "lastfm-finish",
                if busy {
                    "Connecting…"
                } else {
                    "Finish connecting"
                },
            )
            .variant(ButtonVariant::Primary)
            .disabled(busy)
            .on_click(move |_, _, cx| finish_store.update(cx, |s, cx| s.complete_lastfm_auth(cx)))
            .into_any_element(),
        ]);
        return account("last.fm lastfm", description, controls);
    }
    let description = status
        .last_error
        .clone()
        .unwrap_or_else(|| "Not connected".into());
    let store = store.clone();
    let connect = Button::new("lastfm-connect", if busy { "Opening…" } else { "Connect" })
        .variant(ButtonVariant::Secondary)
        .disabled(busy)
        .on_click(move |_, _, cx| store.update(cx, |s, cx| s.start_lastfm_auth(cx)));
    account("last.fm lastfm", description, connect)
}

/// The field for a callback the browser didn't hand back on its own.
fn manual_callback(this: &SettingsDialog, store: &Entity<IntegrationsStore>, busy: bool) -> Item {
    let input = this.soundcloud_callback_input.clone();
    let store = store.clone();
    let field_input = input.clone();
    let title = "Manual callback";
    let description =
        "If your browser didn't hand playhead:// back on its own, paste the redirect URL or code here.";
    let element = div()
        .flex()
        .flex_col()
        .gap(px(theme::SPACE_3))
        .px(px(theme::SPACE_5))
        .py(px(theme::SPACE_4))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(text(title, description))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::SPACE_2))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Field::new(&field_input).compact()),
                )
                .child(
                    Button::new(
                        "soundcloud-complete",
                        if busy { "Connecting…" } else { "Complete" },
                    )
                    .variant(ButtonVariant::Primary)
                    .disabled(busy)
                    .on_click(move |_, window, cx| {
                        let value = input.read(cx).value().to_string();
                        if value.trim().is_empty() {
                            return;
                        }
                        input.update(cx, |state, cx| state.set_value("", window, cx));
                        store.update(cx, |s, cx| s.complete_soundcloud_auth(value, cx));
                    }),
                ),
        );
    Item::new(title, description, element).also("soundcloud")
}

fn soundcloud(
    this: &SettingsDialog,
    store: &Entity<IntegrationsStore>,
    cx: &mut Context<SettingsDialog>,
) -> Vec<Item> {
    let (status, busy) = {
        let read = store.read(cx);
        (read.soundcloud().clone(), read.soundcloud_busy())
    };
    if status.connected {
        let store = store.clone();
        let disconnect = Button::new("soundcloud-disconnect", "Disconnect")
            .variant(ButtonVariant::Secondary)
            .disabled(busy)
            .on_click(move |_, _, cx| store.update(cx, |s, cx| s.disconnect_soundcloud(cx)));
        let description = connected_as(status.username.as_deref(), "Connected");
        return vec![account("soundcloud", description, disconnect)];
    }
    if status.pending_auth {
        let description = status
            .last_error
            .clone()
            .unwrap_or_else(|| "Waiting for you to sign in in your browser…".into());
        let (cancel_store, retry_store) = (store.clone(), store.clone());
        let controls = buttons(vec![
            Button::new("soundcloud-cancel", "Cancel")
                .variant(ButtonVariant::Ghost)
                .disabled(busy)
                .on_click(move |_, _, cx| {
                    cancel_store.update(cx, |s, cx| s.cancel_soundcloud_auth(cx))
                })
                .into_any_element(),
            Button::new("soundcloud-reopen", "Open again")
                .variant(ButtonVariant::Secondary)
                .disabled(busy)
                .on_click(move |_, _, cx| {
                    retry_store.update(cx, |s, cx| s.start_soundcloud_auth(cx))
                })
                .into_any_element(),
        ]);
        return vec![
            account("soundcloud", description, controls),
            manual_callback(this, store, busy),
        ];
    }
    let description = status
        .last_error
        .clone()
        .unwrap_or_else(|| "Not connected".into());
    let store = store.clone();
    let connect = Button::new(
        "soundcloud-connect",
        if busy { "Opening…" } else { "Connect" },
    )
    .variant(ButtonVariant::Secondary)
    .disabled(busy)
    .on_click(move |_, _, cx| store.update(cx, |s, cx| s.start_soundcloud_auth(cx)));
    vec![account("soundcloud", description, connect)]
}

pub fn sections(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Vec<Section> {
    let settings: AppSettings = this.saved(cx).clone();
    let store = this.integrations.clone();
    let mut sections = vec![section(
        "Last.fm",
        vec![
            lastfm(&store, cx),
            switch(
                "lastfm-scrobble",
                "Scrobble plays",
                "Send finished plays to Last.fm",
                settings.lastfm.scrobbling_enabled,
                toggle(cx, |s, on| s.lastfm.scrobbling_enabled = on),
            )
            .also("lastfm scrobbling"),
        ],
    )];
    let mut soundcloud_items = soundcloud(this, &store, cx);
    soundcloud_items.push(switch(
        "soundcloud-enabled",
        "Show SoundCloud in the sidebar",
        "Your SoundCloud collections",
        settings.soundcloud.enabled,
        toggle(cx, |s, on| s.soundcloud.enabled = on),
    ));
    sections.push(section("SoundCloud", soundcloud_items));
    if playhead_core::discord::is_configured() {
        sections.push(section(
            "Discord",
            vec![switch(
                "discord",
                "Show in Discord",
                "What you're playing, as your status",
                settings.discord.enabled,
                toggle(cx, |s, on| s.discord.enabled = on),
            )
            .also("rich presence status")],
        ));
    }
    sections
}
