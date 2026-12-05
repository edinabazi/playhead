//! The Metadata dialog's form: the artwork card, the tag fields, notices and the read-only
//! tables under them.

use std::path::PathBuf;

use gpui_kit::{
    div, img, prelude::*, px, AnyElement, Context, IntoElement, ObjectFit, ParentElement, Styled,
    StyledImage,
};
use playhead_model::format;

use super::dialog::MetadataDialog;
use super::sections::section;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::field::Field;
use crate::widgets::{Button, ButtonVariant};

/// The cover preview in the artwork card.
const COVER: f32 = 96.0;

impl MetadataDialog {
    pub(super) fn artwork_card(&self, editable: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let cover = if self.tracks.len() == 1 {
            self.tracks[0].artwork_file()
        } else {
            None
        };
        let preview: AnyElement = match (&self.picture, cover) {
            (Some((path, _)), _) => img(path.clone())
                .size_full()
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            (None, Some(file)) => img(PathBuf::from(file))
                .size_full()
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            (None, None) => div()
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child("No artwork")
                .into_any_element(),
        };
        div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_6))
            .rounded(px(theme::RADIUS_MD))
            .border_1()
            .border_color(theme::hairline())
            .bg(theme::card())
            .p(px(theme::SPACE_5))
            .child(
                div()
                    .size(px(COVER))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .rounded(px(theme::RADIUS_SM))
                    .bg(theme::wash())
                    .child(preview),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_style(TextStyle::BodyMedium)
                            .text_color(theme::ink())
                            .child("Artwork"),
                    )
                    .child(
                        div()
                            .mt(px(theme::SPACE_1))
                            .text_style(TextStyle::Caption)
                            .text_color(theme::muted())
                            .child("Replaces the cover in the file"),
                    )
                    .child(
                        div().mt(px(theme::SPACE_5)).flex().child(
                            Button::new("choose-image", "Choose image")
                                .variant(ButtonVariant::Secondary)
                                .disabled(!editable)
                                .on_click(cx.listener(|this, _, _, cx| this.choose_image(cx))),
                        ),
                    ),
            )
    }

    /// A tag field under its label.
    pub(super) fn field(&self, index: usize) -> impl IntoElement {
        let (field, input) = &self.inputs[index];
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(theme::SPACE_2))
            .child(
                div()
                    .pl(px(theme::SPACE_1))
                    .text_style(TextStyle::Caption)
                    .text_color(theme::muted())
                    .child(field.label()),
            )
            .child(Field::new(input))
    }

    /// A line above the form: why it cannot save, or what went wrong saving.
    pub(super) fn notice(text: String, error: bool) -> impl IntoElement {
        div()
            .rounded(px(theme::RADIUS_MD))
            .border_1()
            .px(px(theme::SPACE_6))
            .py(px(theme::SPACE_4))
            .text_style(TextStyle::Footnote)
            .when(error, |notice| {
                notice
                    .border_color(theme::alpha(theme::danger(), 0.4))
                    .text_color(theme::danger())
            })
            .when(!error, |notice| {
                notice
                    .border_color(theme::hairline())
                    .bg(theme::card())
                    .text_color(theme::muted())
            })
            .child(text)
    }

    pub(super) fn tables(&self) -> Vec<AnyElement> {
        if self.tracks.len() != 1 {
            return Vec::new();
        }
        let track = &self.tracks[0];
        let file = vec![
            ("Name".to_string(), track.file_name.clone()),
            ("Path".into(), track.path.clone()),
            ("Duration".into(), format::duration(track.duration)),
            (
                "Artwork".into(),
                track
                    .artwork
                    .as_ref()
                    .map_or("None".into(), |artwork| artwork.mime_type.clone()),
            ),
            ("Track ID".into(), track.id.clone()),
        ];
        let mut tables: Vec<AnyElement> = section("File", file)
            .map(IntoElement::into_any_element)
            .into_iter()
            .collect();
        if let Some(inspected) = &self.inspected {
            for (title, rows) in [
                ("Format", &inspected.format),
                ("Common tags", &inspected.common),
                ("Native tags", &inspected.native),
            ] {
                tables.extend(section(title, rows.clone()).map(IntoElement::into_any_element));
            }
        }
        tables
    }
}
