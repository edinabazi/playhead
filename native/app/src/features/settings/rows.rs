//! What every settings pane is built from (the design system's SettingRow): sections of rows
//! on a card with hairline dividers under a quiet heading. Each row carries the words it can be
//! found by, so the same rows serve a pane and the search results.

use gpui_kit::{
    div, prelude::*, px, AnyElement, App, ClickEvent, Div, ElementId, FontWeight, IntoElement,
    ParentElement, SharedString, Styled, Window,
};

use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::segmented::Segmented;
use crate::widgets::{Button, ButtonVariant, Switch};

pub type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A description wraps at about 46 characters, as the design system asks.
const DESCRIPTION_WIDTH: f32 = 360.0;
/// A row is at least this tall, so one with no description sits as tall as its control needs.
const ROW_SETTING: f32 = 48.0;

/// One row, and the words it can be found by (its title and description, matched lazily when
/// searching so switching categories doesn't allocate lowercased search strings).
pub struct Item {
    title: String,
    description: String,
    extra: Vec<String>,
    /// Stays in view while the transparency slider is dragged.
    keeps_while_previewing: bool,
    element: AnyElement,
}

impl Item {
    pub fn new(title: &str, description: &str, element: impl IntoElement) -> Self {
        Self {
            title: title.to_string(),
            description: description.to_string(),
            extra: Vec::new(),
            keeps_while_previewing: false,
            element: element.into_any_element(),
        }
    }

    /// More words to be found by: names people might use for it.
    pub fn also(mut self, words: &str) -> Self {
        self.extra.push(words.to_string());
        self
    }

    pub fn keeps_while_previewing(mut self) -> Self {
        self.keeps_while_previewing = true;
        self
    }

    /// Whether every word of `query` appears in this row, its section or its pane.
    pub fn matches(&self, query: &[String], context: &str) -> bool {
        let mut haystack = format!("{} {}", self.title, self.description);
        for extra in &self.extra {
            haystack.push(' ');
            haystack.push_str(extra);
        }
        let haystack = haystack.to_lowercase();
        query
            .iter()
            .all(|word| haystack.contains(word.as_str()) || context.contains(word.as_str()))
    }
}

/// A heading over its rows.
pub struct Section {
    pub title: SharedString,
    pub items: Vec<Item>,
}

pub fn section(title: impl Into<SharedString>, items: Vec<Item>) -> Section {
    Section {
        title: title.into(),
        items,
    }
}

/// Sections drawn as headed cards. While `previewing`, only the rows that keep stay visible,
/// with headings, cards and dividers cleared, so the window behind shows.
pub fn render(sections: Vec<Section>, previewing: bool) -> Vec<AnyElement> {
    sections
        .into_iter()
        .filter(|section| !section.items.is_empty())
        .map(|section| card(section, previewing).into_any_element())
        .collect()
}

fn card(section: Section, previewing: bool) -> Div {
    let edge = if previewing {
        theme::alpha(theme::hairline(), 0.0)
    } else {
        theme::hairline()
    };
    let mut card = div()
        .flex()
        .flex_col()
        .rounded(px(theme::RADIUS_MD))
        .border_1()
        .border_color(edge)
        .when(!previewing, |card| card.bg(theme::card()));
    for (index, item) in section.items.into_iter().enumerate() {
        if index > 0 {
            // Inset like the rows' text, so the dividers read as part of the list.
            card = card.child(div().ml(px(theme::SPACE_5)).border_t_1().border_color(edge));
        }
        let hidden = previewing && !item.keeps_while_previewing;
        card = card.child(
            div()
                .when(hidden, |row| row.opacity(0.0))
                .child(item.element),
        );
    }
    div()
        .flex()
        .flex_col()
        .mb(px(theme::SPACE_8))
        .child(
            div()
                .mb(px(theme::SPACE_3))
                .pl(px(theme::SPACE_1))
                .text_style(TextStyle::Footnote)
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::muted())
                .when(previewing, |heading| heading.opacity(0.0))
                .child(section.title),
        )
        .child(card)
}

/// The title over its quieter description, with anything that belongs under them (chips, a
/// progress bar). The title is the only bright thing, so a pane scans by its titles.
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
                    .max_w(px(DESCRIPTION_WIDTH))
                    .text_style(TextStyle::Caption)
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
        .px(px(theme::SPACE_5))
        .py(px(theme::SPACE_4))
        .child(text)
        .children(control)
}

/// A row with any control.
pub fn control(title: &str, description: &str, control: impl IntoElement) -> Item {
    let element = row(
        text(title.to_string(), description.to_string()),
        Some(control.into_any_element()),
    );
    Item::new(title, description, element)
}

pub fn switch(
    id: impl Into<ElementId>,
    title: &str,
    description: &str,
    checked: bool,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Item {
    control(
        title,
        description,
        Switch::new(id).checked(checked).on_change(on_change),
    )
}

/// A segmented choice; `width` is each segment's.
#[allow(clippy::too_many_arguments)]
pub fn segmented(
    id: &'static str,
    title: &str,
    description: &str,
    options: impl IntoIterator<Item = impl Into<SharedString>>,
    selected: usize,
    width: f32,
    on_change: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Item {
    let segmented = Segmented::new(id, width)
        .options(options)
        .selected(selected)
        .on_change(on_change);
    control(title, description, segmented)
}

/// A row whose control is a button with a verb: Secondary, or Danger for what removes things.
pub fn button(
    id: impl Into<ElementId>,
    title: &str,
    description: &str,
    verb: &'static str,
    variant: ButtonVariant,
    on_click: Click,
) -> Item {
    control(
        title,
        description,
        Button::new(id, verb).variant(variant).on_click(on_click),
    )
}

/// The pane's scrolling column of sections.
pub fn body(id: impl Into<ElementId>, sections: Vec<AnyElement>) -> AnyElement {
    div()
        .id(id)
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .pt(px(theme::SPACE_7))
        .px(px(theme::SPACE_8))
        // A scrolled column ends at its padding, not at its last child's margin.
        .pb(px(theme::SPACE_8))
        .children(sections)
        .into_any_element()
}

/// The index of `value` among `options`, or the first.
pub fn index_of(options: &[(&str, f64)], value: f64) -> usize {
    options
        .iter()
        .position(|&(_, option)| option == value)
        .unwrap_or(0)
}
