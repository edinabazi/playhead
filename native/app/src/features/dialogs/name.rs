//! The one-field name dialog (`CreatePlaylistDialog.tsx`), used to create and rename playlists
//! and tags.

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    div, prelude::*, AnyElement, Context, DismissEvent, Entity, EventEmitter, FocusHandle,
    Focusable, IntoElement, KeyDownEvent, ParentElement, Render, SharedString, Subscription,
    Window,
};

use super::Accept;
use crate::widgets::field::Field;
use crate::widgets::modal::{self, CloseHandler, Frame};
use crate::widgets::{Button, ButtonVariant};

const WIDTH: f32 = 360.0;

pub struct NameDialog {
    title: SharedString,
    description: SharedString,
    submit_label: SharedString,
    input: Entity<InputState>,
    focus: FocusHandle,
    on_accept: Accept<String>,
    _input_events: Subscription,
}

impl EventEmitter<DismissEvent> for NameDialog {}

impl Focusable for NameDialog {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl NameDialog {
    pub fn new(
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
        submit_label: impl Into<SharedString>,
        initial: &str,
        on_accept: Accept<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial = initial.to_string();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Playlist name")
                .default_value(initial)
        });
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.submit(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        Self {
            title: title.into(),
            description: description.into(),
            submit_label: submit_label.into(),
            input,
            focus: cx.focus_handle(),
            on_accept,
            _input_events: events,
        }
    }

    fn name(&self, cx: &Context<Self>) -> String {
        self.input.read(cx).value().trim().to_string()
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name(cx);
        if name.is_empty() {
            return;
        }
        (self.on_accept)(name, window, cx);
        cx.emit(DismissEvent);
    }
}

impl Render for NameDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let close: CloseHandler = Rc::new(move |_, cx| {
            this.update(cx, |_, cx| cx.emit(DismissEvent)).ok();
        });
        let empty = self.name(cx).is_empty();
        let buttons: Vec<AnyElement> = vec![
            Button::new("name-cancel", "Cancel")
                .variant(ButtonVariant::Ghost)
                .on_click({
                    let close = close.clone();
                    move |_, window, cx| close(window, cx)
                })
                .into_any_element(),
            Button::new("name-submit", self.submit_label.clone())
                .disabled(empty)
                .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
                .into_any_element(),
        ];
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
                self.title.clone(),
                self.description.clone(),
                close.clone(),
            ))
            .child(modal::body().child(Field::new(&self.input)))
            .child(modal::footer(buttons));
        modal::modal(Frame::dialog(WIDTH), panel, close, cx.entity_id(), cx)
    }
}
