//! One smart playlist rule: field, condition and value, and a button that removes it.

use gpui_kit::component::input::InputState;
use gpui_kit::{
    div, prelude::*, px, AnyElement, Context, Entity, IntoElement, ParentElement, SharedString,
    Styled, Window,
};
use playhead_model::records::{FieldKind, SmartPlaylistField, SmartPlaylistOperator};

use super::SmartPlaylistDialog;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::field::Field;
use crate::widgets::select::select;
use crate::widgets::{Icon, IconButton};

/// A between rule's upper bound.
const UPPER_WIDTH: f32 = 80.0;
const REMOVE_ICON: f32 = 14.0;

impl SmartPlaylistDialog {
    pub(super) fn rule_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let rule = &self.draft.rules[index];
        let id = rule.id.clone();
        let kind = rule.field.kind();
        let fields: Vec<SharedString> = SmartPlaylistField::ALL
            .iter()
            .map(|field| field.label().into())
            .collect();
        let operators = kind.operators();
        let field_index = SmartPlaylistField::ALL
            .iter()
            .position(|f| *f == rule.field);
        let operator_index = operators.iter().position(|op| *op == rule.operator);
        let this = cx.entity();
        let field_pick = {
            let (this, id) = (this.clone(), id.clone());
            move |index: usize, window: &mut Window, cx: &mut gpui_kit::App| {
                this.update(cx, |dialog, cx| {
                    dialog.draft.set_field(&id, SmartPlaylistField::ALL[index]);
                    dialog.inputs.remove(&id);
                    dialog.sync(window, cx);
                });
            }
        };
        let operator_pick = {
            let (this, id) = (this.clone(), id.clone());
            move |index: usize, _: &mut Window, cx: &mut gpui_kit::App| {
                this.update(cx, |dialog, cx| {
                    if let Some(rule) = dialog.draft.rule_mut(&id) {
                        rule.operator = rule.field.kind().operators()[index];
                    }
                    dialog.recount(cx);
                });
            }
        };
        let control = |input: &Entity<InputState>| Field::new(input).compact();
        let muted = |text: &'static str| {
            div()
                .text_style(TextStyle::Footnote)
                .text_color(theme::muted())
                .child(text)
        };
        let value: AnyElement = match kind {
            FieldKind::Tag => {
                let tags = self.library.read(cx).shell().tags.clone();
                let names: Vec<SharedString> =
                    tags.iter().map(|tag| tag.name.clone().into()).collect();
                let selected = tags.iter().position(|tag| tag.id == rule.value);
                let (this, id) = (this.clone(), id.clone());
                div()
                    .flex_1()
                    .min_w_0()
                    .child(select(
                        SharedString::from(format!("tag-{id}")),
                        names,
                        selected,
                        "Choose a tag",
                        move |index, _, cx| {
                            let tag_id = tags[index].id.clone();
                            this.update(cx, |dialog, cx| {
                                if let Some(rule) = dialog.draft.rule_mut(&id) {
                                    rule.value = tag_id;
                                }
                                dialog.recount(cx);
                            });
                        },
                    ))
                    .into_any_element()
            }
            FieldKind::Boolean => muted("loved").flex_1().into_any_element(),
            _ => match self.inputs.get(&id) {
                Some(inputs) => div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(theme::SPACE_3))
                    .child(div().flex_1().min_w_0().child(control(&inputs.value)))
                    .when(rule.operator == SmartPlaylistOperator::Between, |row| {
                        row.child(muted("and"))
                            .child(div().w(px(UPPER_WIDTH)).child(control(&inputs.upper)))
                    })
                    .into_any_element(),
                None => div().flex_1().into_any_element(),
            },
        };
        let can_remove = self.draft.rules.len() > 1;
        div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_3))
            .child(select(
                SharedString::from(format!("field-{id}")),
                fields,
                field_index,
                "Field",
                field_pick,
            ))
            .child(select(
                SharedString::from(format!("operator-{id}")),
                operators.iter().map(|op| op.label().into()).collect(),
                operator_index,
                "Condition",
                operator_pick,
            ))
            .child(value)
            .child(
                IconButton::new(SharedString::from(format!("remove-{id}")), Icon::X)
                    .icon_size(REMOVE_ICON)
                    .disabled(!can_remove)
                    .on_click(cx.listener(move |dialog, _, window, cx| {
                        dialog.draft.remove_rule(&id);
                        dialog.sync(window, cx);
                    })),
            )
            .into_any_element()
    }
}
