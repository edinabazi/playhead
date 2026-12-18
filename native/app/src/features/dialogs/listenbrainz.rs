//! Token sign-in for ListenBrainz and compatible servers.
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    div, prelude::*, px, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    IntoElement, KeyDownEvent, ParentElement, Render, Styled, Task, Window,
};
use playhead_core::listenbrainz::{Client, DEFAULT_SERVER};

use crate::stores::IntegrationsStore;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::{
    field::Field,
    modal::{self, CloseHandler, Frame},
    Button, ButtonVariant,
};

pub struct ListenBrainzDialog {
    store: Entity<IntegrationsStore>,
    token: Entity<InputState>,
    server: Entity<InputState>,
    advanced: bool,
    error: Option<&'static str>,
    connecting: Option<Task<()>>,
    saving: bool,
    focus: FocusHandle,
}

impl EventEmitter<DismissEvent> for ListenBrainzDialog {}

impl Focusable for ListenBrainzDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ListenBrainzDialog {
    pub fn new(
        store: Entity<IntegrationsStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let url = store
            .read(cx)
            .listenbrainz()
            .account
            .as_ref()
            .map_or(DEFAULT_SERVER, |a| a.server.as_str())
            .to_owned();
        let token = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("Paste your user token")
        });
        let server = cx.new(|cx| InputState::new(window, cx).default_value(url.clone()));
        for field in [&token, &server] {
            cx.subscribe(field, |this: &mut Self, _, event, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(cx),
                InputEvent::Change => {
                    this.error = None;
                    cx.notify();
                }
                _ => {}
            })
            .detach();
        }
        token.update(cx, |s, cx| s.focus(window, cx));
        Self {
            store,
            token,
            server,
            advanced: url != DEFAULT_SERVER,
            error: None,
            connecting: None,
            saving: false,
            focus: cx.focus_handle(),
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if !self.saving {
            self.connecting = None;
            cx.emit(DismissEvent);
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.connecting.is_some() {
            return;
        }
        let client = match Client::new(&self.server.read(cx).value(), &self.token.read(cx).value())
        {
            Ok(client) => client,
            Err(e) => {
                self.error = Some(e.message());
                cx.notify();
                return;
            }
        };
        let key = self.store.read(cx).listenbrainz_key(client.server());
        self.error = None;
        for field in [&self.token, &self.server] {
            field.update(cx, |s, cx| s.set_disabled(true, cx));
        }
        let validate = cx.background_executor().spawn(async move {
            client
                .validate()
                .map(|username| (client, username))
                .map_err(|e| e.message())
        });
        self.connecting = Some(cx.spawn(async move |this, cx| {
            let result = async {
                let (client, user) = validate.await?;
                let write = this
                    .update(cx, |this, cx| {
                        if let Some(account) = &this.store.read(cx).listenbrainz().account {
                            if account.server != client.server() || account.username != user {
                                return Err("Disconnect the previous account before switching.");
                            }
                        }
                        this.saving = true;
                        cx.notify();
                        Ok(cx.write_credentials(&key, &user, client.token()))
                    })
                    .map_err(|_| "Dialog closed.")??;
                write.await.map_err(|_| {
                    "Couldn’t save the token. Unlock your system keychain and try again."
                })?;
                let result = this
                    .update(cx, |this, cx| {
                        this.store
                            .update(cx, |store, cx| store.connect_listenbrainz(client, user, cx))
                    })
                    .map_err(|_| "Dialog closed.")?;
                if result.is_err() {
                    let _ = cx.update(|cx| cx.delete_credentials(&key)).await;
                }
                result
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                this.connecting = None;
                if let Err(message) = result {
                    for field in [&this.token, &this.server] {
                        field.update(cx, |s, cx| s.set_disabled(false, cx));
                    }
                    this.error = Some(message);
                    cx.notify();
                } else {
                    cx.emit(DismissEvent);
                }
            });
        }));
        cx.notify();
    }
}

impl Render for ListenBrainzDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let close: CloseHandler = Rc::new(move |_, cx| {
            this.update(cx, |this, cx| this.close(cx)).ok();
        });
        let busy = self.connecting.is_some();
        let buttons = vec![
            Button::new("lb-cancel", "Cancel")
                .variant(ButtonVariant::Ghost)
                .disabled(self.saving)
                .on_click(cx.listener(|this, _, _, cx| this.close(cx)))
                .into_any_element(),
            Button::new("lb-submit", if busy { "Connecting…" } else { "Connect" })
                .disabled(busy || self.token.read(cx).value().trim().is_empty())
                .on_click(cx.listener(|this, _, _, cx| this.submit(cx)))
                .into_any_element(),
        ];
        let label = |title: &'static str| {
            div()
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child(title)
        };
        let content = modal::body()
            .flex()
            .flex_col()
            .gap(px(theme::SPACE_3))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(label("User token"))
                    .child(
                        Button::new("lb-get-token", "Get your token ↗")
                            .variant(ButtonVariant::Ghost)
                            .on_click(|_, _, cx| cx.open_url("https://listenbrainz.org/settings/")),
                    ),
            )
            .child(Field::new(&self.token))
            .child(
                div().flex().child(
                    Button::new(
                        "lb-advanced",
                        if self.advanced {
                            "▾ Advanced"
                        } else {
                            "▸ Advanced"
                        },
                    )
                    .variant(ButtonVariant::Ghost)
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.advanced = !this.advanced;
                        cx.notify();
                    })),
                ),
            )
            .when(self.advanced, |body| {
                body.child(label("Server URL"))
                    .child(Field::new(&self.server))
            })
            .when_some(self.error, |body, error| {
                body.child(
                    div()
                        .text_style(TextStyle::Footnote)
                        .text_color(theme::danger())
                        .child(error),
                )
            });
        let panel = div()
            .track_focus(&self.focus)
            .key_context("Dialog")
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.close(cx);
                }
            }))
            .child(modal::header(
                "Connect ListenBrainz",
                "Your token is stored in your system keychain.",
                close.clone(),
            ))
            .child(content)
            .child(modal::footer(buttons));
        modal::modal(Frame::dialog(440.0), panel, close, cx.entity_id(), cx)
    }
}
