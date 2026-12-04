//! What every settings pane is built from (the design system's SettingRow): sections that are
//! only a heading, rows that float with no box, fill or divider, and the Save footer.

use gpui_kit::{
    div, prelude::*, px, AnyElement, App, ClickEvent, Div, ElementId, IntoElement, ParentElement,
    SharedString, Styled, Window,
};

use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::segmented::Segmented;
use crate::widgets::{Button, ButtonVariant, Switch};

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A description wraps at about 46 characters, as the design system asks.
const DESCRIPTION_WIDTH: f32 = 360.0;
/// `row-setting`: a row is at least this tall.
const ROW_SETTING: f32 = 56.0;

/// A callout heading with its rows under it; `SPACE_9` before the next section.
pub fn section(title: impl Into<SharedString>, rows: Vec<AnyElement>) -> Div {
    section_with(title, rows, false)
}

/// A section whose heading can hide, leaving its rows (the transparency preview).
pub fn section_with(
    title: impl Into<SharedString>,
    rows: Vec<AnyElement>,
    heading_hidden: bool,
) -> Div {
    div()
        .flex()
        .flex_col()
        .mb(px(theme::SPACE_9))
        .child(
            div()
                .mb(px(theme::SPACE_1))
                .text_style(TextStyle::Callout)
                .text_color(theme::ink())
                .when(heading_hidden, |heading| heading.opacity(0.0))
                .child(title.into()),
        )
        .children(rows)
}

/// The title over its muted description, with anything that belongs under them (chips, a
/// progress bar).
pub fn text(title: impl Into<SharedString>, description: impl Into<SharedString>) -> Div {
    let description: SharedString = description.into();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_style(TextStyle::Body)
                .text_color(theme::ink())
                .child(title.into()),
        )
        .when(!description.is_empty(), |text| {
            text.child(
                div()
                    .mt(px(theme::SPACE_1 / 2.0))
                    .max_w(px(DESCRIPTION_WIDTH))
                    .text_style(TextStyle::Footnote)
                    .text_color(theme::muted())
                    .child(description),
            )
        })
}

/// One setting: its text, and its control at the end.
pub fn row(text: Div, control: Option<AnyElement>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(theme::SPACE_8))
        .min_h(px(ROW_SETTING))
        .py(px(theme::SPACE_4))
        .child(text)
        .children(control)
}

pub fn switch_row(
    id: impl Into<ElementId>,
    title: &'static str,
    description: &'static str,
    checked: bool,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let control = Switch::new(id).checked(checked).on_change(on_change);
    row(text(title, description), Some(control.into_any_element())).into_any_element()
}

/// A segmented choice; `width` is each segment's.
pub fn segmented_row(
    id: &'static str,
    title: &'static str,
    description: &'static str,
    options: impl IntoIterator<Item = &'static str>,
    selected: usize,
    width: f32,
    on_change: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let control = Segmented::new(id, width)
        .options(options)
        .selected(selected)
        .on_change(on_change);
    row(text(title, description), Some(control.into_any_element())).into_any_element()
}

/// A row whose control is a button with a verb: Secondary, or Danger for what removes things.
pub fn button_row(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    verb: &'static str,
    variant: ButtonVariant,
    on_click: Click,
) -> AnyElement {
    let button = Button::new(id, verb).variant(variant).on_click(on_click);
    row(text(title, description), Some(button.into_any_element())).into_any_element()
}

/// The pane's scrolling column of sections.
pub fn body(id: &'static str, sections: Vec<AnyElement>) -> AnyElement {
    div()
        .id(id)
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .pt(px(theme::SPACE_7))
        .px(px(theme::SPACE_8))
        .children(sections)
        .into_any_element()
}

/// The status line, a plain Reset and the screen's one filled Save, under a hairline.
pub fn footer(status: String, changed: bool, on_reset: Click, on_save: Click) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(theme::SPACE_3))
        .h(px(ROW_SETTING))
        .pl(px(theme::SPACE_8))
        .pr(px(theme::SPACE_7))
        .border_t_1()
        .border_color(theme::hairline())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_style(TextStyle::Footnote)
                .text_color(theme::muted())
                .child(status),
        )
        .child(
            Button::new("settings-reset", "Reset")
                .variant(ButtonVariant::Ghost)
                .disabled(!changed)
                .on_click(on_reset),
        )
        .child(
            Button::new("settings-save", "Save")
                .variant(ButtonVariant::Primary)
                .disabled(!changed)
                .on_click(on_save),
        )
        .into_any_element()
}
