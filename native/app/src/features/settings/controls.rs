//! The pieces every settings pane is built from (`SettingsControls.tsx`): the rounded card, a
//! titled row with a switch or a segmented choice, the action row and the Save footer.

use gpui_kit::{
    div, prelude::*, px, AnyElement, App, ClickEvent, Div, ElementId, FontWeight, IntoElement,
    ParentElement, SharedString, Styled, Window,
};

use crate::theme;
use crate::widgets::icon::{icon, Icon};
use crate::widgets::switch::Switch;

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// `rounded-[22px] border border-white/10 bg-white/[0.035] p-4`.
pub fn card() -> Div {
    div()
        .w_full()
        .rounded(px(22.0))
        .border_1()
        .border_color(theme::white(0.1))
        .bg(theme::white(0.035))
        .p(px(16.0))
}

/// The card's title over its muted description.
pub fn title_block(title: impl Into<SharedString>, description: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(
            div()
                .mt(px(4.0))
                .max_w(px(460.0))
                .text_size(px(12.0))
                .line_height(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::text_secondary())
                .child(description.into()),
        )
}

/// A card with a title, a description and a switch on the right.
pub fn switch_card(
    id: impl Into<ElementId>,
    title: &'static str,
    description: &'static str,
    checked: bool,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    card().child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .child(title_block(title, description))
            .child(Switch::new(id).checked(checked).on_change(on_change)),
    )
}

/// A card with a pill of choices on the right (`SettingsOptionGroup`).
pub fn option_card(
    id: &'static str,
    title: &'static str,
    description: &'static str,
    options: &[(&'static str, f64)],
    value: f64,
    on_change: impl Fn(f64, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    let buttons = options.iter().map(|&(label, option)| {
        let on_change = on_change.clone();
        let active = option == value;
        div()
            .id(SharedString::from(format!("{id}-{label}")))
            .h(px(28.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .rounded_full()
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .when(active, |pill| {
                pill.bg(theme::primary())
                    .text_color(theme::primary_foreground())
            })
            .when(!active, |pill| {
                pill.text_color(theme::text_secondary())
                    .hover(|s| s.text_color(theme::foreground()))
            })
            .on_click(move |_, window, cx| on_change(option, window, cx))
            .child(label)
    });
    card().child(
        div()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(16.0))
            .child(title_block(title, description))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .rounded_full()
                    .bg(theme::white(0.06))
                    .p(px(4.0))
                    .children(buttons),
            ),
    )
}

/// A whole-card button with an optional icon tile and a chevron (Advanced actions, Find
/// duplicate tracks).
pub fn action_card(
    id: impl Into<ElementId>,
    leading: Option<Icon>,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    on_click: Click,
) -> impl IntoElement {
    let group: SharedString = "settings-action".into();
    card()
        .id(id)
        .group(group.clone())
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .cursor_pointer()
        .hover(|s| s.bg(theme::white(0.065)))
        .on_click(on_click)
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(12.0))
                .flex_1()
                .min_w_0()
                .children(leading.map(|name| {
                    div()
                        .size(px(36.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(14.0))
                        .bg(theme::white(0.1))
                        .child(icon(name, 17.0, theme::text_secondary()))
                }))
                .child(title_block(title, description)),
        )
        .child(
            div()
                .size(px(32.0))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(icon(Icon::ChevronRight, 17.0, theme::text_secondary())),
        )
}

/// The status line with Reset and Save, pinned to the pane's bottom.
pub fn footer(status: String, changed: bool, on_reset: Click, on_save: Click) -> AnyElement {
    let pill = |id: &'static str, label: &'static str, primary: bool, handler: Click| {
        div()
            .id(id)
            .h(px(36.0))
            .px(px(16.0))
            .flex()
            .items_center()
            .rounded_full()
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .when(primary, |pill| {
                pill.bg(theme::primary())
                    .text_color(theme::primary_foreground())
            })
            .when(!primary, |pill| pill.text_color(theme::text_secondary()))
            .when(!changed, |pill| {
                pill.opacity(if primary { 0.45 } else { 0.4 })
            })
            .when(changed, |pill| {
                pill.cursor_pointer()
                    .hover(move |s| {
                        if primary {
                            s.bg(theme::primary_alpha(0.9))
                        } else {
                            s.bg(theme::white(0.1)).text_color(theme::foreground())
                        }
                    })
                    .on_click(handler)
            })
            .child(label)
    };
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .flex()
        .items_center()
        .justify_between()
        .px(px(20.0))
        .py(px(16.0))
        // Electron blurs what scrolls under it; without blur, a darker fill hides it.
        .bg(theme::dialog_background())
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::text_secondary())
                .child(status),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(pill("settings-reset", "Reset", false, on_reset))
                .child(pill("settings-save", "Save", true, on_save)),
        )
        .into_any_element()
}

/// The scrolling column a pane's cards sit in, leaving room for the footer.
pub fn pane_body(id: &'static str, children: Vec<AnyElement>, footer_room: bool) -> AnyElement {
    div()
        .id(id)
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap(px(12.0))
        .overflow_y_scroll()
        .pr(px(4.0))
        .pb(px(if footer_room { 80.0 } else { 16.0 }))
        .children(children)
        .into_any_element()
}
