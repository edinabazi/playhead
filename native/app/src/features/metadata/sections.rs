//! The read-only tables under the form (`MetadataSection`): File, Format, Common and Native tags.

use gpui_kit::{div, prelude::*, px, FontWeight, IntoElement, ParentElement, Styled};

use crate::theme;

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
            .mt(px(20.0))
            .child(
                div()
                    .mb(px(8.0))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::text_secondary())
                    .child(title),
            )
            .child(
                div()
                    .overflow_hidden()
                    .rounded(px(18.0))
                    .border_1()
                    .border_color(theme::white(0.1))
                    .children(rows.into_iter().enumerate().map(|(index, (label, value))| {
                        div()
                            .flex()
                            .gap(px(12.0))
                            .px(px(12.0))
                            .py(px(8.0))
                            .text_size(px(12.0))
                            .when(index > 0, |row| {
                                row.border_t_1().border_color(theme::white(0.1))
                            })
                            .child(
                                div()
                                    .w(px(132.0))
                                    .flex_none()
                                    .text_color(theme::text_secondary())
                                    .child(label),
                            )
                            .child(div().flex_1().min_w_0().child(value))
                    })),
            ),
    )
}
