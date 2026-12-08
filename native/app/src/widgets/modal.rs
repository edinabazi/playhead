//! The dialog shell every confirm and form shares (`DeletePlaylistDialog.tsx` and friends): a
//! `scrim` that closes on click, and a `sheet` with a title, a description and a close button.

use std::rc::Rc;

use gpui_kit::{
    deferred, div, prelude::*, px, AnyElement, App, ElementId, EntityId, FontWeight, IntoElement,
    MouseButton, ParentElement, SharedString, Styled, Window,
};

use super::{dialog_motion, surface, Icon, IconButton};
use crate::theme::{self, TextStyle, TypeStyled};

pub type CloseHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// Where a modal sits.
pub struct Frame {
    pub width: f32,
    /// Distance from the window's top; `None` centres the panel.
    pub top: Option<f32>,
    pub padding: f32,
}

impl Frame {
    /// The confirm and form dialogs: centred, with room around the content.
    pub fn dialog(width: f32) -> Self {
        Self {
            width,
            top: None,
            padding: theme::SPACE_8,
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
    let card = surface::sheet(
        div()
            .id("modal-panel")
            .relative()
            .w_full()
            .max_w(px(frame.width))
            .overflow_hidden(),
    )
    .p(px(frame.padding))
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
            Some(top) => backdrop.items_start().pt(px(top)).px(px(theme::SPACE_8)),
            None => backdrop.items_center().px(px(theme::SPACE_8)),
        })
        .bg(theme::scrim())
        .occlude()
        .when(!exiting, |backdrop| {
            backdrop.on_mouse_down(MouseButton::Left, move |_, window, cx| on_close(window, cx))
        })
        .child(dialog_motion::panel_motion(card, dialog, exiting, cx));
    deferred(dialog_motion::overlay_motion(backdrop, dialog, exiting, cx))
        .with_priority(2)
        .into_any_element()
}

/// The title, the muted description and the close button.
pub fn header(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    on_close: CloseHandler,
) -> impl IntoElement {
    div()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(theme::SPACE_6))
        .child(title_block(title, description))
        .child(
            // Up against the corner, the close button's own padding lines its glyph up with
            // the title.
            div().mt(px(-theme::SPACE_2)).mr(px(-theme::SPACE_3)).child(
                IconButton::new("modal-close", Icon::X)
                    .title("Close")
                    .on_click(move |_, window, cx| on_close(window, cx)),
            ),
        )
}

/// A dialog's title over its muted description.
pub fn title_block(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
) -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(theme::SPACE_2))
        .child(
            div()
                .text_style(TextStyle::Callout)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::ink())
                .child(title.into()),
        )
        .child(
            div()
                .text_style(TextStyle::Footnote)
                .text_color(theme::muted())
                .child(description.into()),
        )
}

/// The right-aligned button row at the bottom of a dialog.
pub fn footer(buttons: Vec<AnyElement>) -> impl IntoElement {
    div()
        .mt(px(theme::SPACE_8))
        .flex()
        .justify_end()
        .gap(px(theme::SPACE_3))
        .children(buttons)
}

/// A dialog's body under its header.
pub fn body() -> gpui_kit::Div {
    div().mt(px(theme::SPACE_7))
}
