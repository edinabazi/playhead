//! The dialog shell every confirm and form shares (`DeletePlaylistDialog.tsx` and friends): a
//! dimmed backdrop that closes on click, and a rounded glass panel with a title, a description
//! and a close button.

use std::rc::Rc;

use gpui_kit::{
    deferred, div, prelude::*, px, AnyElement, App, ElementId, EntityId, FontWeight, Hsla,
    IntoElement, MouseButton, ParentElement, SharedString, Styled, Window,
};

use super::{dialog_motion, Icon, IconButton};
use crate::theme;

pub type CloseHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// Where a modal sits and how it looks.
pub struct Frame {
    pub width: f32,
    /// Distance from the window's top; `None` centres the panel.
    pub top: Option<f32>,
    pub scrim: f32,
    pub background: Hsla,
    pub padding: f32,
}

impl Frame {
    /// The confirm and form dialogs: centred, `bg-black/40`, `p-3`.
    pub fn dialog(width: f32) -> Self {
        Self {
            width,
            top: None,
            scrim: 0.4,
            background: theme::dialog_background(),
            padding: 12.0,
        }
    }
}

/// Draws `panel` over everything, `frame.width` wide at most, with Electron's dialog motion.
/// `dialog` is the dialog's entity, which the app marks while its exit plays.
pub fn modal(
    frame: Frame,
    panel: impl IntoElement,
    on_close: CloseHandler,
    dialog: EntityId,
    cx: &App,
) -> AnyElement {
    let exiting = dialog_motion::is_exiting(dialog, cx);
    let card = div()
        .id("modal-panel")
        .relative()
        .w_full()
        .max_w(px(frame.width))
        .overflow_hidden()
        .rounded(px(28.0))
        .border_1()
        .border_color(theme::white(0.1))
        .bg(frame.background)
        .p(px(frame.padding))
        .shadow_2xl()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(panel);
    let backdrop = div()
        .id(ElementId::NamedInteger(
            "modal-backdrop".into(),
            dialog.as_u64(),
        ))
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .justify_center()
        .map(|backdrop| match frame.top {
            Some(top) => backdrop.items_start().pt(px(top)).px(px(24.0)),
            None => backdrop.items_center().px(px(20.0)),
        })
        .bg(theme::black(frame.scrim))
        .occlude()
        .when(!exiting, |backdrop| {
            backdrop.on_mouse_down(MouseButton::Left, move |_, window, cx| on_close(window, cx))
        })
        .child(dialog_motion::panel_motion(card, dialog, exiting, cx));
    deferred(dialog_motion::overlay_motion(backdrop, dialog, exiting))
        .with_priority(2)
        .into_any_element()
}

/// The title, the muted description and the round close button.
pub fn header(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    on_close: CloseHandler,
) -> impl IntoElement {
    div()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(12.0))
        .px(px(8.0))
        .pt(px(4.0))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(15.0))
                        .line_height(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .line_height(px(20.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::text_secondary())
                        .child(description.into()),
                ),
        )
        .child(
            IconButton::new("modal-close", Icon::X)
                .tooltip("Close")
                .on_click(move |_, window, cx| on_close(window, cx)),
        )
}

/// The right-aligned button row at the bottom of a dialog.
pub fn footer(buttons: Vec<AnyElement>) -> impl IntoElement {
    div()
        .mt(px(16.0))
        .flex()
        .justify_end()
        .gap(px(8.0))
        .px(px(8.0))
        .pb(px(4.0))
        .children(buttons)
}
