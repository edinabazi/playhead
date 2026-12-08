//! Asks before closing the Metadata dialog over unsaved edits. Enters like any dialog; like
//! Electron's, it has no exit of its own.

use gpui_kit::{
    deferred, div, prelude::*, px, Context, IntoElement, MouseButton, ParentElement, Styled,
};

use super::dialog::MetadataDialog;
use crate::theme;
use crate::widgets::{dialog_motion, modal, surface, Button, ButtonVariant};

const WIDTH: f32 = 390.0;

impl MetadataDialog {
    pub(super) fn discard_confirmation(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dialog = cx.entity_id();
        let buttons = vec![
            Button::new("keep-editing", "Keep editing")
                .variant(ButtonVariant::Ghost)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.confirm_discard = false;
                    cx.notify();
                }))
                .into_any_element(),
            Button::new("discard", "Discard changes")
                .on_click(cx.listener(|_, _, _, cx| cx.emit(gpui_kit::DismissEvent)))
                .into_any_element(),
        ];
        let card = surface::sheet(div().w(px(WIDTH)))
            .p(px(theme::SPACE_8))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(modal::title_block(
                "Discard your changes?",
                "Closing now loses the edits you haven't saved",
            ))
            .child(modal::footer(buttons));
        deferred(dialog_motion::overlay_motion(
            div()
                .id("discard-backdrop")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::scrim())
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.confirm_discard = false;
                        cx.notify();
                    }),
                )
                .child(dialog_motion::panel_motion(card, dialog, false, cx)),
            dialog,
            false,
            cx,
        ))
        .with_priority(3)
    }
}
