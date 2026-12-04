//! New / Edit Smart Playlist (`SmartPlaylistDialog.tsx`): a name, all-or-any, and rows of
//! field, condition and value, with a live count of matching tracks.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{
    div, prelude::*, px, AnyElement, AppContext, Context, DismissEvent, Entity, EventEmitter,
    FocusHandle, Focusable, FontWeight, IntoElement, KeyDownEvent, ParentElement, Render,
    SharedString, Styled, Subscription, Window,
};
use playhead_model::actions::SmartPlaylistDraft;
use playhead_model::records::{FieldKind, MatchMode, SmartPlaylistField, SmartPlaylistOperator};

use super::Accept;
use crate::stores::LibraryStore;
use crate::theme;
use crate::widgets::icon::{icon, Icon};
use crate::widgets::modal::{self, CloseHandler, Frame};
use crate::widgets::select::select;
use crate::widgets::{Button, ButtonVariant, IconButton};

const WIDTH: f32 = 600.0;

struct RuleInputs {
    value: Entity<InputState>,
    upper: Entity<InputState>,
    _subscriptions: [Subscription; 2],
}

pub struct SmartPlaylistDialog {
    library: Entity<LibraryStore>,
    editing: bool,
    draft: SmartPlaylistDraft,
    name: Entity<InputState>,
    inputs: HashMap<String, RuleInputs>,
    count: u64,
    focus: FocusHandle,
    on_accept: Accept<SmartPlaylistDraft>,
    _name_events: Subscription,
}

impl EventEmitter<DismissEvent> for SmartPlaylistDialog {}

impl Focusable for SmartPlaylistDialog {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SmartPlaylistDialog {
    /// `initial` is the playlist being edited, or `None` for a new one.
    pub fn new(
        library: Entity<LibraryStore>,
        initial: Option<SmartPlaylistDraft>,
        on_accept: Accept<SmartPlaylistDraft>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let editing = initial.is_some();
        let draft = initial.unwrap_or_else(SmartPlaylistDraft::blank);
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Playlist name")
                .default_value(draft.name.clone())
        });
        let name_events =
            cx.subscribe_in(
                &name,
                window,
                |this, input, event, window, cx| match event {
                    InputEvent::Change => {
                        this.draft.name = input.read(cx).value().to_string();
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.submit(window, cx),
                    _ => {}
                },
            );
        name.update(cx, |input, cx| input.focus(window, cx));
        let mut dialog = Self {
            library,
            editing,
            draft,
            name,
            inputs: HashMap::new(),
            count: 0,
            focus: cx.focus_handle(),
            on_accept,
            _name_events: name_events,
        };
        dialog.sync(window, cx);
        dialog
    }

    /// Makes value inputs for new rules, drops those of removed rules and recounts.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .draft
            .rules
            .iter()
            .map(|rule| rule.id.clone())
            .collect();
        self.inputs.retain(|id, _| ids.contains(id));
        for rule in self.draft.rules.clone() {
            if self.inputs.contains_key(&rule.id) {
                continue;
            }
            let make = |text: String, window: &mut Window, cx: &mut Context<Self>| {
                cx.new(|cx| InputState::new(window, cx).default_value(text))
            };
            let value = make(rule.value.clone(), window, cx);
            let upper = make(rule.value2.clone().unwrap_or_default(), window, cx);
            let watch = |input: &Entity<InputState>,
                         upper: bool,
                         id: String,
                         window: &mut Window,
                         cx: &mut Context<Self>| {
                cx.subscribe_in(input, window, move |this, input, event, window, cx| {
                    if !matches!(event, InputEvent::Change) {
                        if matches!(event, InputEvent::PressEnter { .. }) {
                            this.submit(window, cx);
                        }
                        return;
                    }
                    let text = input.read(cx).value().to_string();
                    if let Some(rule) = this.draft.rule_mut(&id) {
                        if upper {
                            rule.value2 = Some(text);
                        } else {
                            rule.value = text;
                        }
                    }
                    this.recount(cx);
                })
            };
            let subscriptions = [
                watch(&value, false, rule.id.clone(), window, cx),
                watch(&upper, true, rule.id.clone(), window, cx),
            ];
            self.inputs.insert(
                rule.id.clone(),
                RuleInputs {
                    value,
                    upper,
                    _subscriptions: subscriptions,
                },
            );
        }
        self.recount(cx);
    }

    fn recount(&mut self, cx: &mut Context<Self>) {
        let store = self.library.read(cx).store();
        self.count = store
            .count_smart_draft(self.draft.match_str(), &self.draft.rules_json())
            .unwrap_or(0);
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.draft.can_save() {
            return;
        }
        let mut draft = self.draft.clone();
        draft.name = draft.name.trim().to_string();
        (self.on_accept)(draft, window, cx);
        cx.emit(DismissEvent);
    }

    fn rule_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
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
        let control = |input: &Entity<InputState>| {
            div()
                .h(px(32.0))
                .flex()
                .items_center()
                .rounded(px(12.0))
                .border_1()
                .border_color(theme::white(0.1))
                .bg(theme::white(0.055))
                .font_weight(FontWeight::MEDIUM)
                .child(
                    Input::new(input)
                        .appearance(false)
                        .w_full()
                        .h_full()
                        .px(px(8.0))
                        .text_size(px(13.0))
                        .text_color(theme::foreground()),
                )
        };
        let muted = |text: &'static str| {
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::text_secondary())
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
                    .gap(px(8.0))
                    .child(control(&inputs.value).flex_1().min_w_0())
                    .when(rule.operator == SmartPlaylistOperator::Between, |row| {
                        row.child(muted("and"))
                            .child(control(&inputs.upper).w(px(80.0)))
                    })
                    .into_any_element(),
                None => div().flex_1().into_any_element(),
            },
        };
        let can_remove = self.draft.rules.len() > 1;
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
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
                    .icon_size(14.0)
                    .disabled(!can_remove)
                    .on_click(cx.listener(move |dialog, _, window, cx| {
                        dialog.draft.remove_rule(&id);
                        dialog.sync(window, cx);
                    })),
            )
            .into_any_element()
    }
}

impl Render for SmartPlaylistDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let close: CloseHandler = Rc::new(move |_, cx| {
            this.update(cx, |_, cx| cx.emit(DismissEvent)).ok();
        });
        let title = if self.editing {
            "Edit Smart Playlist"
        } else {
            "New Smart Playlist"
        };
        let match_mode = self.draft.match_mode;
        let rows: Vec<AnyElement> = (0..self.draft.rules.len())
            .map(|index| self.rule_row(index, cx))
            .collect();
        let entity = cx.entity();
        let count = self.count;
        let panel = div()
            .track_focus(&self.focus)
            .key_context("Dialog")
            .capture_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(DismissEvent);
                }
            }))
            .child(modal::header(
                title,
                "Tracks that match the rules are added automatically as your library changes.",
                close.clone(),
            ))
            .child(
                div()
                    .mt(px(16.0))
                    .px(px(8.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .h(px(40.0))
                            .flex()
                            .items_center()
                            .rounded(px(18.0))
                            .border_1()
                            .border_color(theme::white(0.1))
                            .bg(theme::white(0.055))
                            .font_weight(FontWeight::MEDIUM)
                            .child(
                                Input::new(&self.name)
                                    .appearance(false)
                                    .w_full()
                                    .h_full()
                                    .px(px(12.0))
                                    .text_size(px(14.0))
                                    .text_color(theme::foreground()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::text_secondary())
                            .child("Match")
                            .child(select(
                                "match-mode",
                                vec!["all".into(), "any".into()],
                                Some(if match_mode == MatchMode::All { 0 } else { 1 }),
                                "all",
                                move |index, _, cx| {
                                    entity.update(cx, |dialog, cx| {
                                        dialog.draft.match_mode = if index == 0 {
                                            MatchMode::All
                                        } else {
                                            MatchMode::Any
                                        };
                                        dialog.recount(cx);
                                    });
                                },
                            ))
                            .child("of these rules"),
                    )
                    .child(
                        div()
                            .id("smart-rules")
                            .max_h(px(300.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .children(rows),
                    )
                    .child(
                        div()
                            .id("add-rule")
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::text_secondary())
                            .cursor_pointer()
                            .hover(|s| s.text_color(theme::foreground()))
                            .on_click(cx.listener(|dialog, _, window, cx| {
                                dialog.draft.add_rule();
                                dialog.sync(window, cx);
                            }))
                            .child(icon(Icon::Plus, 14.0, theme::text_secondary()))
                            .child("Add rule"),
                    ),
            )
            .child(
                div()
                    .mt(px(16.0))
                    .px(px(8.0))
                    .pb(px(4.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::text_secondary())
                            .child(format!(
                                "{count} {}",
                                if count == 1 {
                                    "track matches"
                                } else {
                                    "tracks match"
                                }
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.0))
                            .child(
                                Button::new("smart-cancel", "Cancel")
                                    .variant(ButtonVariant::Ghost)
                                    .on_click({
                                        let close = close.clone();
                                        move |_, window, cx| close(window, cx)
                                    }),
                            )
                            .child(
                                Button::new(
                                    "smart-save",
                                    if self.editing { "Save" } else { "Create" },
                                )
                                .disabled(!self.draft.can_save())
                                .on_click(
                                    cx.listener(|dialog, _, window, cx| dialog.submit(window, cx)),
                                ),
                            ),
                    ),
            );
        modal::modal(Frame::dialog(WIDTH), panel, close)
    }
}
