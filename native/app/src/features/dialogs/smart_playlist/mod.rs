//! New / Edit Smart Playlist (`SmartPlaylistDialog.tsx`): a name, all-or-any, and rows of
//! field, condition and value, with a live count of matching tracks.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    div, prelude::*, px, AnyElement, AppContext, Context, DismissEvent, Entity, EventEmitter,
    FocusHandle, Focusable, IntoElement, KeyDownEvent, ParentElement, Render, Styled, Subscription,
    Window,
};
use playhead_model::actions::SmartPlaylistDraft;
use playhead_model::records::{MatchMode, SmartPlaylistEntry};

use super::Accept;
use crate::stores::LibraryStore;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::field::Field;
use crate::widgets::modal::{self, CloseHandler, Frame};
use crate::widgets::select::select;
use crate::widgets::{button, Button, ButtonVariant};

mod rule;

const WIDTH: f32 = 640.0;
/// The rules scroll past this.
const RULES_HEIGHT: f32 = 340.0;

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
        let leaf_rules: Vec<_> = self.draft.leaf_rules().into_iter().cloned().collect();
        let ids: Vec<String> = leaf_rules.iter().map(|rule| rule.id.clone()).collect();
        self.inputs.retain(|id, _| ids.contains(id));
        for rule in leaf_rules {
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
        let can_remove_top = self.draft.rules.len() > 1;
        let rows: Vec<AnyElement> = self
            .draft
            .rules
            .iter()
            .map(|entry| match entry {
                SmartPlaylistEntry::Rule(rule) => self.rule_row(rule, can_remove_top, cx),
                SmartPlaylistEntry::Group(group) => self.group_box(group, can_remove_top, cx),
            })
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
                "Matching tracks join as your library changes",
                close.clone(),
            ))
            .child(
                modal::body()
                    .flex()
                    .flex_col()
                    .gap(px(theme::SPACE_6))
                    .child(Field::new(&self.name))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::SPACE_3))
                            .text_style(TextStyle::Footnote)
                            .text_color(theme::muted())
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
                            .max_h(px(RULES_HEIGHT))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(theme::SPACE_3))
                            .children(rows),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(theme::SPACE_2))
                            .ml(px(-button::PADDING))
                            .child(
                                Button::new("add-rule", "Add rule")
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(cx.listener(|dialog, _, window, cx| {
                                        dialog.draft.add_rule();
                                        dialog.sync(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("add-group", "Add group")
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(cx.listener(|dialog, _, window, cx| {
                                        dialog.draft.add_group();
                                        dialog.sync(window, cx);
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .mt(px(theme::SPACE_8))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_style(TextStyle::Footnote)
                            .text_color(theme::muted())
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
                            .gap(px(theme::SPACE_3))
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
        modal::modal(Frame::dialog(WIDTH), panel, close, cx.entity_id(), cx)
    }
}
