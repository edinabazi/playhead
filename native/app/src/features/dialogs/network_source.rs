//! Dialog for adding a network music source: Subsonic / Navidrome, Jellyfin / Emby, WebDAV,
//! SMB share, or direct HTTP/HTTPS audio stream URL.

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    div, prelude::*, px, AnyElement, Context, DismissEvent, Entity, EventEmitter, FocusHandle,
    Focusable, IntoElement, KeyDownEvent, ParentElement, Render, SharedString, Styled,
    Subscription, Task, Window,
};
use playhead_model::network::{self, NetworkServer, NetworkServerKind};

use super::Accept;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::chip::Chip;
use crate::widgets::field::Field;
use crate::widgets::modal::{self, CloseHandler, Frame};
use crate::widgets::{Button, ButtonVariant};

const WIDTH: f32 = 480.0;
const KINDS: [NetworkServerKind; 5] = [
    NetworkServerKind::Subsonic,
    NetworkServerKind::Jellyfin,
    NetworkServerKind::WebDav,
    NetworkServerKind::Smb,
    NetworkServerKind::DirectUrl,
];

pub struct NetworkSourceDialog {
    kind: NetworkServerKind,
    name: Entity<InputState>,
    url: Entity<InputState>,
    username: Entity<InputState>,
    password: Entity<InputState>,
    status: Option<(bool, String)>,
    testing: bool,
    _test_task: Option<Task<()>>,
    focus: FocusHandle,
    on_accept: Accept<NetworkServer>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for NetworkSourceDialog {}

impl Focusable for NetworkSourceDialog {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl NetworkSourceDialog {
    pub fn new(
        on_accept: Accept<NetworkServer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let kind = NetworkServerKind::Subsonic;
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Home NAS"));
        let url =
            cx.new(|cx| InputState::new(window, cx).placeholder(kind.url_placeholder()));
        let username = cx.new(|cx| InputState::new(window, cx).placeholder("Username"));
        let password =
            cx.new(|cx| InputState::new(window, cx).placeholder("Password or API key"));
        let mut subs = Vec::new();
        for field in [&name, &url, &username, &password] {
            subs.push(cx.subscribe_in(field, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change => {
                    this.status = None;
                    cx.notify();
                }
                _ => {}
            }));
        }
        url.update(cx, |input, cx| input.focus(window, cx));
        Self {
            kind,
            name,
            url,
            username,
            password,
            status: None,
            testing: false,
            _test_task: None,
            focus: cx.focus_handle(),
            on_accept,
            _subs: subs,
        }
    }

    fn set_kind(&mut self, kind: NetworkServerKind, window: &mut Window, cx: &mut Context<Self>) {
        if self.kind == kind {
            return;
        }
        self.kind = kind;
        self.status = None;
        self.url.update(cx, |input, cx| {
            input.set_placeholder(kind.url_placeholder(), window, cx)
        });
        cx.notify();
    }

    fn build_server(&self, cx: &Context<Self>) -> NetworkServer {
        NetworkServer::new(
            self.kind,
            self.name.read(cx).value().to_string(),
            self.url.read(cx).value().to_string(),
            self.username.read(cx).value().to_string(),
            self.password.read(cx).value().to_string(),
        )
    }

    fn can_submit(&self, cx: &Context<Self>) -> bool {
        !self.url.read(cx).value().trim().is_empty()
    }

    fn test_connection(&mut self, cx: &mut Context<Self>) {
        if self.testing || !self.can_submit(cx) {
            return;
        }
        let server = self.build_server(cx);
        self.testing = true;
        self.status = None;
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { network::test_server(&server) });
        self._test_task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.testing = false;
                this.status = Some(match result {
                    Ok(msg) => (true, msg),
                    Err(err) => (false, err),
                });
                cx.notify();
            });
        }));
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        let server = self.build_server(cx);
        (self.on_accept)(server, window, cx);
        cx.emit(DismissEvent);
    }

    fn labeled(label: &'static str, input: &Entity<InputState>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(theme::SPACE_2))
            .child(
                div()
                    .text_style(TextStyle::Caption)
                    .text_color(theme::muted())
                    .child(label),
            )
            .child(Field::new(input))
    }
}

impl Render for NetworkSourceDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let close: CloseHandler = Rc::new(move |_, cx| {
            this.update(cx, |_, cx| cx.emit(DismissEvent)).ok();
        });
        let can_submit = self.can_submit(cx);
        let kinds = KINDS.into_iter().map(|kind| {
            let selected = self.kind == kind;
            Chip::new(SharedString::from(kind.label()), kind.label(), selected).on_click(
                cx.listener(move |this, _, window, cx| this.set_kind(kind, window, cx)),
            )
        });
        let buttons: Vec<AnyElement> = vec![
            Button::new(
                "network-test",
                if self.testing { "Testing…" } else { "Test" },
            )
            .variant(ButtonVariant::Secondary)
            .disabled(!can_submit || self.testing)
            .on_click(cx.listener(|this, _, _, cx| this.test_connection(cx)))
            .into_any_element(),
            Button::new("network-cancel", "Cancel")
                .variant(ButtonVariant::Ghost)
                .on_click({
                    let close = close.clone();
                    move |_, window, cx| close(window, cx)
                })
                .into_any_element(),
            Button::new("network-submit", "Add & Sync")
                .disabled(!can_submit)
                .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
                .into_any_element(),
        ];

        let mut content = modal::body()
            .flex()
            .flex_col()
            .gap(px(theme::SPACE_5))
            .child(div().flex().flex_wrap().gap(px(theme::SPACE_2)).children(kinds))
            .child(Self::labeled("Name", &self.name))
            .child(Self::labeled("Address / URL", &self.url));
        if self.kind.needs_credentials() {
            content = content
                .child(Self::labeled("Username (optional for Jellyfin API key)", &self.username))
                .child(Self::labeled("Password / API key", &self.password));
        }
        if let Some((ok, message)) = &self.status {
            content = content.child(
                div()
                    .text_style(TextStyle::Footnote)
                    .text_color(if *ok { theme::ink() } else { theme::danger() })
                    .child(message.clone()),
            );
        }

        let panel = div()
            .track_focus(&self.focus)
            .key_context("Dialog")
            .capture_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(DismissEvent);
                }
            }))
            .child(modal::header(
                "Add network source",
                "Stream from Navidrome, Subsonic, Jellyfin, WebDAV, SMB, or a direct URL.",
                close.clone(),
            ))
            .child(content)
            .child(modal::footer(buttons));
        modal::modal(Frame::dialog(WIDTH), panel, close, cx.entity_id(), cx)
    }
}
