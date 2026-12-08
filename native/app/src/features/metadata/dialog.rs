//! The Metadata dialog (`MetadataDialog.tsx`): artwork, the editable tag fields, and the file,
//! format and tag tables. Saving writes only the edited tags.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    deferred, div, prelude::*, px, App, AppContext, Context, DismissEvent, EventEmitter,
    FocusHandle, Focusable, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    PathPromptOptions, Render, SharedString, Styled, Subscription, Window,
};
use playhead_core::tags::{inspect_track_metadata, read_track_tags, InspectedMetadata, Picture};
use playhead_model::metadata::{can_save, MetadataField, MetadataForm, SAVE_UNSUPPORTED};
use playhead_model::records::LibraryTrack;

use crate::theme;
use crate::widgets::button::ButtonSize;
use crate::widgets::{dialog_motion, modal, surface, Button, ButtonVariant};

/// Writes the edited fields for one or more tracks and returns an error to show, if any.
pub type SaveMetadata = Rc<
    dyn Fn(
        &[LibraryTrack],
        MetadataForm,
        HashSet<MetadataField>,
        Option<Picture>,
        &mut App,
    ) -> Result<(), String>,
>;

pub(super) const FIELDS: usize = 11;
const WIDTH: f32 = 672.0;

pub struct MetadataDialog {
    pub(super) tracks: Vec<LibraryTrack>,
    pub(super) inspected: Option<InspectedMetadata>,
    baseline: MetadataForm,
    form: MetadataForm,
    /// Fields actually edited by the user; in batch mode untouched mixed fields stay preserved.
    edited_fields: HashSet<MetadataField>,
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
        tracks: Vec<LibraryTrack>,
        on_save: SaveMetadata,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let is_batch = tracks.len() > 1;
        let inspected = if tracks.len() == 1 {
            inspect_track_metadata(Path::new(&tracks[0].path))
                .map_err(|error| {
                    log::warn!("reading tags of {} failed: {error:?}", tracks[0].path)
                })
                .ok()
        } else {
            None
        };
        let mut mixed = HashSet::new();
        let baseline = if is_batch {
            let forms: Vec<MetadataForm> = tracks
                .iter()
                .map(|t| {
                    read_track_tags(Path::new(&t.path), false)
                        .map(|tags| MetadataForm::from_tags(&tags))
                        .unwrap_or_default()
                })
                .collect();
            let mut merged = MetadataForm::default();
            for field in MetadataField::GRID
                .into_iter()
                .chain([MetadataField::Comment])
            {
                let first = forms.first().map(|f| f.get(field)).unwrap_or("");
                if forms.iter().all(|f| f.get(field) == first) {
                    merged.set(field, first.to_string());
                } else {
                    mixed.insert(field);
                }
            }
            merged
        } else {
            inspected
                .as_ref()
                .map(|inspected| MetadataForm::from_tags(&inspected.tags))
                .unwrap_or_default()
        };
        let editable = tracks.iter().any(|t| can_save(&t.path));
        let mut inputs = Vec::with_capacity(FIELDS);
        let mut subscriptions = Vec::with_capacity(FIELDS);
        for field in MetadataField::GRID
            .into_iter()
            .chain([MetadataField::Comment])
        {
            let value = baseline.get(field).to_string();
            let is_mixed = mixed.contains(&field);
            let input = cx.new(|cx| {
                let mut state = InputState::new(window, cx).default_value(value);
                if is_mixed {
                    state = state.placeholder("Keep existing (mixed)");
                }
                state.set_disabled(!editable, cx);
                state
            });
            subscriptions.push(cx.subscribe_in(
                &input,
                window,
                move |this, input, event, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.form.set(field, input.read(cx).value().to_string());
                        this.edited_fields.insert(field);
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
            edited_fields: HashSet::new(),
            inspected,
            tracks,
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
        !self.edited_fields.is_empty() || self.form != self.baseline || self.picture.is_some()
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
        match (self.on_save)(
            &self.tracks,
            self.form.clone(),
            self.edited_fields.clone(),
            picture,
            cx,
        ) {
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
        let editable_count = self.tracks.iter().filter(|t| can_save(&t.path)).count();
        let editable = editable_count > 0;
        let is_batch = self.tracks.len() > 1;
        let subtitle = if is_batch {
            if editable_count == self.tracks.len() {
                format!("Editing {} tracks — untouched fields stay as-is", self.tracks.len())
            } else {
                format!(
                    "Editing {} of {} tracks ({} read-only)",
                    editable_count,
                    self.tracks.len(),
                    self.tracks.len() - editable_count
                )
            }
        } else {
            self.tracks
                .first()
                .map(|t| t.title.clone())
                .unwrap_or_default()
        };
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
                SharedString::from(subtitle),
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
        deferred(dialog_motion::overlay_motion(backdrop, dialog, exiting, cx)).with_priority(2)
    }
}
