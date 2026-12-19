//! SoundCloud comment composer (`CommentComposer.tsx`): a button in the player's top row that
//! opens a floating input pinned to the current playhead timestamp and posts a comment.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    deferred, div, prelude::*, px, Context, Entity, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Render, Styled, Subscription, Task, Window,
};
use playhead_model::format;

use super::now_playing::player_button;
use crate::stores::{IntegrationsStore, PlaybackStore};
use crate::theme;
use crate::widgets::field::Field;
use crate::widgets::{surface, Button, ButtonVariant, Icon};

const POPOVER_WIDTH: f32 = 320.0;

pub struct CommentComposer {
    playback: Entity<PlaybackStore>,
    integrations: Entity<IntegrationsStore>,
    open_time: Option<f64>,
    open_track_id: Option<String>,
    input: Option<Entity<InputState>>,
    posting: bool,
    _input_sub: Option<Subscription>,
    _post_task: Option<Task<()>>,
    _subs: [Subscription; 2],
}

impl CommentComposer {
    pub fn new(
        playback: Entity<PlaybackStore>,
        integrations: Entity<IntegrationsStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut last_track: Option<(String, bool)> = playback
            .read(cx)
            .track()
            .map(|t| (t.id.clone(), t.is_soundcloud()));
        let subs = [
            cx.observe(&playback, move |this, playback, cx| {
                let next = playback
                    .read(cx)
                    .track()
                    .map(|t| (t.id.clone(), t.is_soundcloud()));
                let current_id = next.as_ref().map(|(id, _)| id.clone());
                if this.open_time.is_some() && current_id != this.open_track_id {
                    last_track = next;
                    this.close(cx);
                } else if next != last_track {
                    last_track = next;
                    cx.notify();
                }
            }),
            cx.observe(&integrations, |_, _, cx| cx.notify()),
        ];
        Self {
            playback,
            integrations,
            open_time: None,
            open_track_id: None,
            input: None,
            posting: false,
            _input_sub: None,
            _post_task: None,
            _subs: subs,
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.open_time = None;
        self.open_track_id = None;
        self.input = None;
        self._input_sub = None;
        self.posting = false;
        cx.notify();
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_time.is_some() {
            self.close(cx);
            return;
        }
        let (track_id, time) = {
            let pb = self.playback.read(cx);
            let Some(track) = pb.track().filter(|t| t.is_soundcloud()) else {
                return;
            };
            (track.id.clone(), pb.status().position)
        };
        let placeholder = format!("Comment at {}", format::duration(time));
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let sub = cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.submit(window, cx);
            }
        });
        input.update(cx, |state, cx| state.focus(window, cx));
        self.open_time = Some(time);
        self.open_track_id = Some(track_id);
        self.input = Some(input);
        self._input_sub = Some(sub);
        cx.notify();
    }

    fn submit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.posting {
            return;
        }
        let Some(time) = self.open_time else { return };
        let Some(input) = self.input.clone() else {
            return;
        };
        let body = input.read(cx).value().to_string();
        if body.trim().is_empty() {
            return;
        }
        let Some(track) = self
            .playback
            .read(cx)
            .track()
            .filter(|t| t.is_soundcloud())
            .cloned()
        else {
            self.close(cx);
            return;
        };
        self.posting = true;
        cx.notify();
        let task = self.integrations.update(cx, |int, cx| {
            int.post_soundcloud_comment(track, body, time, cx)
        });
        self._post_task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.posting = false;
                if result.is_ok() {
                    this.close(cx);
                } else {
                    cx.notify();
                }
            });
        }));
    }
}

impl Render for CommentComposer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let show = self.integrations.read(cx).soundcloud().connected
            && self
                .playback
                .read(cx)
                .track()
                .is_some_and(|t| t.is_soundcloud());
        if !show {
            return div().into_any_element();
        }
        let is_open = self.open_time.is_some();
        let entity = cx.entity();
        let tooltip = if is_open {
            "Close comment"
        } else {
            "Comment at this moment"
        };
        let trigger = player_button("sc-comment", Icon::MessageCircle, is_open, tooltip).on_click(
            move |_, window, cx| {
                entity.update(cx, |this, cx| this.toggle(window, cx));
            },
        );

        let popover = self.input.as_ref().map(|input| {
            let posting = self.posting;
            let can_post = !posting && !input.read(cx).value().trim().is_empty();
            let post_entity = cx.entity();
            let close_entity = cx.entity();
            deferred(
                div()
                    .absolute()
                    .top(px(super::now_playing::TOOL_BUTTON + theme::SPACE_2))
                    .right_0()
                    .w(px(POPOVER_WIDTH))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down_out(move |_, _, cx| {
                        close_entity.update(cx, |this, cx| this.close(cx));
                    })
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                        if event.keystroke.key == "escape" {
                            this.close(cx);
                            cx.stop_propagation();
                        }
                    }))
                    .child(
                        surface::popover(div())
                            .p(px(theme::SPACE_3))
                            .flex()
                            .items_center()
                            .gap(px(theme::SPACE_2))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Field::new(input).compact()),
                            )
                            .child(
                                Button::new(
                                    "sc-comment-post",
                                    if posting { "Posting…" } else { "Post" },
                                )
                                .variant(ButtonVariant::Primary)
                                .disabled(!can_post)
                                .on_click(move |_, window, cx| {
                                    post_entity.update(cx, |this, cx| this.submit(window, cx));
                                }),
                            ),
                    ),
            )
            .with_priority(3)
        });

        div()
            .relative()
            .flex_none()
            .child(trigger)
            .children(popover)
            .into_any_element()
    }
}
