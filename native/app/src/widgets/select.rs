//! The smart playlist dialog's `<select>`s (`controlClass`): a bordered button showing the
//! choice that opens a Playhead menu of the options, the chosen one checked, under the button.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, App, Bounds, ElementId, FontWeight, IntoElement, ParentElement, Pixels,
    SharedString, Styled, Window,
};

use crate::theme;
use crate::widgets::icon::{icon, Icon};
use crate::widgets::menu::{self, Align, MenuItem, MenuMotion, MenuSpec, Placement};
use crate::window::no_drag;

type Pick = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;

/// `options` in menu order; `selected` is the index shown on the button.
pub fn select(
    id: impl Into<ElementId>,
    options: Vec<SharedString>,
    selected: Option<usize>,
    placeholder: &'static str,
    on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let id = id.into();
    let owner = SharedString::from(format!("select-{id}"));
    let label: SharedString = selected
        .and_then(|index| options.get(index).cloned())
        .unwrap_or_else(|| placeholder.into());
    let on_pick: Pick = Rc::new(on_pick);
    let trigger = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let probe = trigger.clone();
    div()
        .on_children_prepainted(move |children, _, _| {
            if let Some(button) = children.first() {
                probe.set(*button);
            }
        })
        .child(
            no_drag(div())
                .id(id)
                .flex()
                .items_center()
                .gap(px(6.0))
                .h(px(32.0))
                .px(px(8.0))
                .rounded(px(12.0))
                .border_1()
                .border_color(theme::white(0.1))
                .bg(theme::white(0.055))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::foreground())
                .child(label)
                .child(icon(Icon::ChevronDown, 12.0, theme::text_secondary()))
                .on_click(move |_, window, cx| {
                    let (options, on_pick) = (options.clone(), on_pick.clone());
                    let bounds = trigger.get();
                    let width = f32::from(bounds.size.width).max(160.0);
                    let build = move |_: &App| {
                        MenuSpec::new(width).items(options.iter().enumerate().map(
                            |(index, option)| {
                                let on_pick = on_pick.clone();
                                MenuItem::text(option.clone())
                                    .checked(selected == Some(index))
                                    .on_select(move |window, cx| on_pick(index, window, cx))
                            },
                        ))
                    };
                    let placement = Placement::Below {
                        trigger: bounds,
                        align: Align::Left,
                        gap: 4.0,
                    };
                    menu::toggle(
                        owner.clone(),
                        placement,
                        MenuMotion::None,
                        build,
                        window,
                        cx,
                    );
                }),
        )
}
