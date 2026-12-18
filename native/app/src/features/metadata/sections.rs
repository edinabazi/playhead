//! The read-only tables under the form (`MetadataSection`): File, Format, Common and Native tags,
//! each a card of rows under a muted heading, like a settings section.

use gpui_kit::{div, prelude::*, px, FontWeight, IntoElement, ParentElement, Styled};

use crate::theme::{self, TextStyle, TypeStyled};

/// The label column.
const LABEL_WIDTH: f32 = 132.0;

/// A titled two-column table; empty values are left out, and an empty table draws nothing.
pub fn section(title: &'static str, rows: Vec<(String, String)>) -> Option<impl IntoElement> {
    let rows: Vec<_> = rows
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .collect();
    if rows.is_empty() {
        return None;
    }
    Some(
        div()
            .child(
                div()
                    .mb(px(theme::SPACE_3))
                    .pl(px(theme::SPACE_1))
                    .text_style(TextStyle::Footnote)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::muted())
                    .child(title),
            )
            .child(
                div()
                    .overflow_hidden()
                    .rounded(px(theme::RADIUS_MD))
                    .border_1()
                    .border_color(theme::hairline())
                    .bg(theme::card())
                    .children(rows.into_iter().enumerate().map(|(index, (label, value))| {
                        div()
                            .flex()
                            .gap(px(theme::SPACE_5))
                            .px(px(theme::SPACE_6))
                            .py(px(theme::SPACE_4))
                            .text_style(TextStyle::Footnote)
                            .when(index > 0, |row| {
                                row.border_t_1().border_color(theme::hairline())
                            })
                            .child(
                                div()
                                    .w(px(LABEL_WIDTH))
                                    .flex_none()
                                    .text_color(theme::muted())
                                    .child(label),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(theme::ink())
                                    .child(value),
                            )
                    })),
            ),
    )
}
