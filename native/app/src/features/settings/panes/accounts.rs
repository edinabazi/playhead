//! Accounts: Last.fm, ListenBrainz, SoundCloud and Discord, each signed in or out here.

use gpui_kit::{
    div, prelude::*, px, AnyElement, Context, Entity, IntoElement, MouseButton, ParentElement,
    Styled,
};
use playhead_model::settings::AppSettings;
use playhead_model::soundcloud::COLLECTION_OPTIONS;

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

fn listenbrainz(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Section {
    let store = &this.integrations;
    let lb = store.read(cx).listenbrainz();
    let mut controls = Vec::new();
    let mut description = "Not connected".to_string();
    if lb.account.is_none() || lb.needs_token() {
        let connect = this.hooks.connect_listenbrainz.clone();
        controls.push(
            Button::new(
                "lb-connect",
                if lb.needs_token() {
                    "Reconnect"
                } else {
                    "Connect"
                },
            )
            .variant(ButtonVariant::Secondary)
            .on_click(move |_, window, cx| connect(window, cx))
            .into_any_element(),
        );
    }
    if let Some(account) = &lb.account {
        description = format!("Connected as {}", account.username);
        if !account.queue.is_empty() {
            description.push_str(&format!(" · {} queued", account.queue.len()));
        }
        let store = store.clone();
        controls.push(
            Button::new("lb-disconnect", "Disconnect")
                .variant(ButtonVariant::Secondary)
                .disabled(lb.busy)
                .on_click(move |_, _, cx| store.update(cx, |s, cx| s.disconnect_listenbrainz(cx)))
                .into_any_element(),
        );
    }
    if let Some(error) = lb.error {
        description = error.to_string();
    }
    let mut items = vec![account("ListenBrainz", description, buttons(controls))];
    if let Some(account) = &lb.account {
        let (scrobble, now_playing) = (account.scrobble, account.now_playing);
        let (plays, status) = (store.clone(), store.clone());
        items.push(
            switch(
                "lb-plays",
                "Scrobble plays",
                "Send listens to ListenBrainz after half a track or four minutes",
                scrobble,
                move |on, _, cx| {
                    plays.update(cx, |s, cx| s.set_listenbrainz_sharing(*on, now_playing, cx))
                },
            )
            .also("listenbrainz scrobbling"),
        );
        items.push(
            switch(
                "lb-now",
                "Share now playing",
                "Show what you’re playing on ListenBrainz",
                now_playing,
                move |on, _, cx| {
                    status.update(cx, |s, cx| s.set_listenbrainz_sharing(scrobble, *on, cx))
                },
            )
            .also("listenbrainz status"),
        );
    }
    section("ListenBrainz", items)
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
    sections.push(listenbrainz(this, cx));
    let mut soundcloud_items = soundcloud(this, &store, cx);
    soundcloud_items.push(switch(
        "soundcloud-enabled",
        "Show SoundCloud in the sidebar",
        "Your SoundCloud collections",
        settings.soundcloud.enabled,
        toggle(cx, |s, on| s.soundcloud.enabled = on),
    ));
    soundcloud_items.push(
        switch(
            "soundcloud-like-sync",
            "Sync likes with SoundCloud",
            "Hearts on SoundCloud tracks like or unlike them on SoundCloud",
            settings.soundcloud.like_sync_enabled,
            toggle(cx, |s, on| s.soundcloud.like_sync_enabled = on),
        )
        .also("soundcloud heart favourite favorite"),
    );
    soundcloud_items.push(
        switch(
            "soundcloud-station",
            "Auto-play related tracks",
            "Keep playing similar SoundCloud tracks when the queue ends",
            settings.soundcloud.station_enabled,
            toggle(cx, |s, on| s.soundcloud.station_enabled = on),
        )
        .also("soundcloud radio station related"),
    );
    soundcloud_items.push(
        switch(
            "soundcloud-comments",
            "Show comments on waveform",
            "Display timed SoundCloud comments along the waveform",
            settings.soundcloud.comments_enabled,
            toggle(cx, |s, on| s.soundcloud.comments_enabled = on),
        )
        .also("soundcloud waveform comments"),
    );
    if settings.soundcloud.comments_enabled {
        soundcloud_items.push(
            switch(
                "soundcloud-comment-popups",
                "Pop up comments during playback",
                "Show each comment briefly as the playhead passes it",
                settings.soundcloud.comment_popups_enabled,
                toggle(cx, |s, on| s.soundcloud.comment_popups_enabled = on),
            )
            .also("soundcloud waveform comments popup"),
        );
    }
    sections.push(section("SoundCloud", soundcloud_items));
    if settings.soundcloud.enabled {
        let mut collection_items = Vec::with_capacity(COLLECTION_OPTIONS.len());
        for opt in COLLECTION_OPTIONS {
            let checked = settings
                .soundcloud
                .visible_collections
                .iter()
                .any(|id| id == opt.id);
            let opt_id = opt.id;
            let entity = cx.entity();
            let sw_id = match opt.id {
                "playlists" => "sc-col-playlists",
                "liked-tracks" => "sc-col-liked-tracks",
                "liked-playlists" => "sc-col-liked-playlists",
                "uploads" => "sc-col-uploads",
                "reposted-tracks" => "sc-col-reposted-tracks",
                "reposted-playlists" => "sc-col-reposted-playlists",
                "feed" => "sc-col-feed",
                _ => "sc-col-other",
            };
            collection_items.push(
                switch(
                    sw_id,
                    opt.label,
                    opt.description,
                    checked,
                    move |on: &bool, _: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
                        let on = *on;
                        entity.update(cx, |this, cx| {
                            this.set(cx, |s| {
                                let list = &mut s.soundcloud.visible_collections;
                                if on {
                                    if !list.iter().any(|v| v == opt_id) {
                                        list.push(opt_id.to_string());
                                    }
                                } else {
                                    list.retain(|v| v != opt_id);
                                }
                            })
                        });
                    },
                )
                .also("soundcloud collections sidebar"),
            );
        }
        sections.push(section("SoundCloud Collections", collection_items));
    }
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
