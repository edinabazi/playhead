//! The Metadata dialog (`MetadataDialog.tsx`): artwork, the editable tag fields, and the file,
//! format and tag tables. Saving writes only the edited tags.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    deferred, div, prelude::*, px, App, AppContext, Context, DismissEvent, EventEmitter,
    FocusHandle, Focusable, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    PathPromptOptions, Render, SharedString, Styled, Subscription, Window,
};
use playhead_core::tags::{inspect_track_metadata, InspectedMetadata, Picture};
use playhead_model::metadata::{can_save, MetadataField, MetadataForm, SAVE_UNSUPPORTED};
use playhead_model::records::LibraryTrack;

use crate::theme;
use crate::widgets::button::ButtonSize;
use crate::widgets::{dialog_motion, modal, surface, Button, ButtonVariant};

/// Writes the changes for a track and returns an error to show, if any.
pub type SaveMetadata =
    Rc<dyn Fn(&LibraryTrack, MetadataForm, Option<Picture>, &mut App) -> Result<(), String>>;

pub(super) const FIELDS: usize = 11;
const WIDTH: f32 = 672.0;

pub struct MetadataDialog {
    pub(super) track: LibraryTrack,
    pub(super) inspected: Option<InspectedMetadata>,
    baseline: MetadataForm,
    form: MetadataForm,
    pub(super) inputs: Vec<(MetadataField, gpui_kit::Entity<InputState>)>,
    pub(super) picture: Option<(PathBuf, Picture)>,
    error: Option<String>,
    pub(super) confirm_discard: bool,
    focus: FocusHandle,
    on_save: SaveMetadata,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for MetadataDialog {}

impl Focusable for MetadataDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl MetadataDialog {
    pub fn new(
        track: LibraryTrack,
        on_save: SaveMetadata,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let inspected = inspect_track_metadata(Path::new(&track.path))
            .map_err(|error| log::warn!("reading tags of {} failed: {error:?}", track.path))
            .ok();
        let baseline = inspected
            .as_ref()
            .map(|inspected| MetadataForm::from_tags(&inspected.tags))
            .unwrap_or_default();
        let editable = can_save(&track.path);
        let mut inputs = Vec::with_capacity(FIELDS);
        let mut subscriptions = Vec::with_capacity(FIELDS);
        for field in MetadataField::GRID
            .into_iter()
            .chain([MetadataField::Comment])
        {
            let value = baseline.get(field).to_string();
            let input = cx.new(|cx| {
                let mut state = InputState::new(window, cx).default_value(value);
                state.set_disabled(!editable, cx);
                state
            });
            subscriptions.push(cx.subscribe_in(
                &input,
                window,
                move |this, input, event, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.form.set(field, input.read(cx).value().to_string());
                        cx.notify();
                    }
                },
            ));
            inputs.push((field, input));
        }
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            form: baseline.clone(),
            baseline,
            inspected,
            track,
            inputs,
            picture: None,
            error: None,
            confirm_discard: false,
            focus,
            on_save,
            _subscriptions: subscriptions,
        }
    }

    fn dirty(&self) -> bool {
        self.form != self.baseline || self.picture.is_some()
    }

    fn request_close(&mut self, cx: &mut Context<Self>) {
        if self.dirty() {
            self.confirm_discard = true;
            cx.notify();
        } else {
            cx.emit(DismissEvent);
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let picture = self.picture.as_ref().map(|(_, picture)| picture.clone());
        match (self.on_save)(&self.track, self.form.clone(), picture, cx) {
            Ok(()) => cx.emit(DismissEvent),
            Err(error) => {
                self.error = Some(error);
                cx.notify();
            }
        }
    }

    pub(super) fn choose_image(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose Image".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let lower = path.to_string_lossy().to_lowercase();
            let mime_type = if lower.ends_with(".png") {
                "image/png"
            } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
                "image/jpeg"
            } else {
                return;
            };
            let Ok(data) = std::fs::read(&path) else {
                return;
            };
            this.update(cx, |this, cx| {
                this.picture = Some((
                    path,
                    Picture {
                        mime_type: mime_type.into(),
                        data,
                    },
                ));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for MetadataDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editable = can_save(&self.track.path);
        let viewport = f32::from(window.viewport_size().height);
        let mut grid = div().flex().flex_col().gap(px(theme::SPACE_6));
        for pair in (0..MetadataField::GRID.len()).collect::<Vec<_>>().chunks(2) {
            grid = grid.child(
                div()
                    .flex()
                    .gap(px(theme::SPACE_5))
                    .children(pair.iter().map(|&index| self.field(index))),
            );
        }
        let header = div()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(theme::SPACE_6))
            .child(modal::title_block(
                "Metadata",
                SharedString::from(self.track.title.clone()),
            ))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(theme::SPACE_3))
                    .child(
                        Button::new("metadata-cancel", "Cancel")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Small)
                            .on_click(cx.listener(|this, _, _, cx| this.request_close(cx))),
                    )
                    .child(
                        Button::new("metadata-save", "Save")
                            .size(ButtonSize::Small)
                            .disabled(!editable)
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    ),
            );
        let body = modal::body()
            .id("metadata-body")
            .max_h(px(viewport * 0.64))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(theme::SPACE_7))
            .when(!editable, |body| {
                body.child(Self::notice(SAVE_UNSUPPORTED.into(), false))
            })
            .children(self.error.clone().map(|error| Self::notice(error, true)))
            .child(self.artwork_card(editable, cx))
            .child(grid.child(div().flex().child(self.field(FIELDS - 1))))
            .children(self.tables());
        let panel = surface::sheet(div())
            .id("metadata-panel")
            .track_focus(&self.focus)
            .key_context("Dialog")
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    if this.confirm_discard {
                        this.confirm_discard = false;
                        cx.notify();
                    } else {
                        this.request_close(cx);
                    }
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .w_full()
            .max_w(px(WIDTH))
            .max_h(px(viewport * 0.84))
            .overflow_hidden()
            .p(px(theme::SPACE_8))
            .child(header)
            .child(body);
        let confirm = self.confirm_discard.then(|| self.discard_confirmation(cx));
        let (dialog, exiting) = (
            cx.entity_id(),
            dialog_motion::is_exiting(cx.entity_id(), cx),
        );
        let backdrop = div()
            .id("metadata-backdrop")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .px(px(theme::SPACE_8))
            .bg(theme::scrim())
            .occlude()
            .when(!exiting, |backdrop| {
                backdrop.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.request_close(cx)),
                )
            })
            .child(dialog_motion::panel_motion(panel, dialog, exiting, cx))
            .children(confirm);
        deferred(dialog_motion::overlay_motion(backdrop, dialog, exiting)).with_priority(2)
    }
}
