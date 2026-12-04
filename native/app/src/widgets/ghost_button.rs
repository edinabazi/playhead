//! The renderer's `Button variant="ghost" size="icon-sm"`: a 32 px `rounded-lg` square with a
//! 14 px icon, muted until hovered (`hover:bg-muted hover:text-foreground`), held lit while its
//! menu is open and at half opacity when disabled.

use gpui_kit::{div, prelude::*, px, Div, ElementId, SharedString, Stateful, Styled};

use super::icon::icon_stroke;
use super::Icon;
use crate::theme;
use crate::window::no_drag;

pub fn ghost_icon_button(
    id: impl Into<ElementId>,
    icon: Icon,
    size: f32,
    stroke: f32,
    open: bool,
    disabled: bool,
    tooltip: Option<SharedString>,
) -> Stateful<Div> {
    let id = id.into();
    let group = SharedString::from(format!("ghost-{id}"));
    let color = if open {
        theme::foreground()
    } else {
        theme::text_secondary()
    };
    let mut glyph = icon_stroke(icon, 14.0, color, stroke);
    if !disabled {
        glyph = glyph.group_hover(group.clone(), |style| style.text_color(theme::foreground()));
    }
    let button = no_drag(div())
        .id(id)
        .group(group)
        .flex()
        .flex_none()
        .size(px(size))
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .when(open, |button| button.bg(theme::white(0.08)))
        .when(disabled, |button| button.opacity(0.5))
        .when(!disabled, |button| {
            button.hover(|style| style.bg(theme::white(0.08)))
        })
        .child(glyph);
    match tooltip {
        Some(text) => button.tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
        }),
        None => button,
    }
}
