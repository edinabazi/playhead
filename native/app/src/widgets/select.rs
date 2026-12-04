//! A native-looking `<select>`: a small bordered button showing the current choice that opens a
//! menu of the options (the renderer's `controlClass` selects).

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::{
    div, px, App, ElementId, FontWeight, IntoElement, ParentElement, SharedString, Styled, Window,
};

use crate::theme;
use crate::widgets::icon::{icon, Icon};

type Pick = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;

/// `options` in menu order; `selected` is the index shown on the button.
pub fn select(
    id: impl Into<ElementId>,
    options: Vec<SharedString>,
    selected: Option<usize>,
    placeholder: &'static str,
    on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let label: SharedString = selected
        .and_then(|index| options.get(index).cloned())
        .unwrap_or_else(|| placeholder.into());
    let on_pick: Pick = Rc::new(on_pick);
    Button::new(id)
        .ghost()
        .compact()
        .h(px(32.0))
        .px(px(8.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(theme::white(0.1))
        .bg(theme::white(0.055))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::foreground())
                .child(label)
                .child(icon(Icon::ChevronDown, 12.0, theme::text_secondary())),
        )
        .dropdown_menu(move |mut menu, _, _| {
            for (index, option) in options.iter().enumerate() {
                let on_pick = on_pick.clone();
                menu = menu.item(
                    PopupMenuItem::new(option.clone())
                        .checked(selected == Some(index))
                        .on_click(move |_, window, cx| on_pick(index, window, cx)),
                );
            }
            menu
        })
}
