//! Yes-or-no dialogs with a red confirm (`DeletePlaylistDialog.tsx`, `DeleteTagDialog.tsx`,
//! `RemoveFolderDialog.tsx`, `RemoveTracksFromPlaylistDialog.tsx`).

use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, AnyElement, Context, DismissEvent, EventEmitter, FocusHandle, Focusable,
    IntoElement, KeyDownEvent, ParentElement, Render, SharedString, Window,
};

use super::Accept;
use crate::widgets::modal::{self, CloseHandler, Frame};
use crate::widgets::{Button, ButtonVariant};

const WIDTH: f32 = 380.0;

pub struct ConfirmDialog {
    title: SharedString,
    description: SharedString,
    confirm_label: SharedString,
    focus: FocusHandle,
    on_accept: Accept<()>,
}

impl EventEmitter<DismissEvent> for ConfirmDialog {}

impl Focusable for ConfirmDialog {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ConfirmDialog {
    pub fn new(
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
        confirm_label: impl Into<SharedString>,
        on_accept: Accept<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            title: title.into(),
            description: description.into(),
            confirm_label: confirm_label.into(),
            focus,
            on_accept,
        }
    }
}

impl Render for ConfirmDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let close: CloseHandler = Rc::new(move |_, cx| {
            this.update(cx, |_, cx| cx.emit(DismissEvent)).ok();
        });
        let buttons: Vec<AnyElement> = vec![
            Button::new("confirm-cancel", "Cancel")
                .variant(ButtonVariant::Ghost)
                .on_click({
                    let close = close.clone();
                    move |_, window, cx| close(window, cx)
                })
                .into_any_element(),
            Button::new("confirm-accept", self.confirm_label.clone())
                .variant(ButtonVariant::Danger)
                .on_click(cx.listener(|this, _, window, cx| {
                    (this.on_accept)((), window, cx);
                    cx.emit(DismissEvent);
                }))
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
            .child(modal::footer(buttons));
        modal::modal(Frame::dialog(WIDTH), panel, close, cx.entity_id(), cx)
    }
}
