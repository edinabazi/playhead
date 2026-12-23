//! The renderer's `Button variant="ghost" size="icon-sm"`: a 32 px `rounded-lg` square with a
//! 14 px icon, muted until hovered (`hover:bg-muted hover:text-foreground`), held lit while its
//! menu is open and at half opacity when disabled.

use gpui_kit::{div, prelude::*, px, Div, ElementId, SharedString, Stateful, Styled};

use super::icon::icon_stroke;
use super::tooltip::{self, Side};
use super::Icon;
use crate::theme;
use crate::window::no_drag;

pub const ICON: f32 = 14.0;
const DISABLED_OPACITY: f32 = 0.5;
const TOOLTIP_GAP: f32 = 8.0;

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
    let color = if open { theme::ink() } else { theme::muted() };
    let mut glyph = icon_stroke(icon, ICON, color, stroke);
    if !disabled {
        glyph = glyph.group_hover(group.clone(), |style| style.text_color(theme::ink()));
    }
    let button = no_drag(div())
        .id(id)
        .group(group)
        .flex()
        .flex_none()
        .size(px(size))
        .items_center()
        .justify_center()
        .rounded(px(theme::RADIUS_SM))
        .when(open, |button| button.bg(theme::wash_tint()))
        .when(disabled, |button| button.opacity(DISABLED_OPACITY))
        .when(!disabled, |button| {
            button.hover(|style| style.bg(theme::hover_tint()))
        })
        .child(glyph);
    match tooltip {
        Some(text) => tooltip::tooltip(button, text, (Side::Top, TOOLTIP_GAP), false),
        None => button,
    }
}
