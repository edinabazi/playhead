//! The Metadata dialog (`MetadataDialog.tsx`): artwork, the editable tag fields, and the file,
//! format and tag tables. Saving writes only the edited tags.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{
    deferred, div, img, prelude::*, px, AnyElement, App, AppContext, Context, DismissEvent,
    EventEmitter, FocusHandle, Focusable, FontWeight, IntoElement, KeyDownEvent, MouseButton,
    ObjectFit, ParentElement, PathPromptOptions, Render, SharedString, Styled, StyledImage,
    Subscription, Window,
};
use playhead_core::tags::{inspect_track_metadata, InspectedMetadata, Picture};
use playhead_model::format;
use playhead_model::metadata::{can_save, MetadataField, MetadataForm, SAVE_UNSUPPORTED};
use playhead_model::records::LibraryTrack;

use super::sections::section;
use crate::theme;
use crate::widgets::{dialog_motion, Button, ButtonVariant};

/// Writes the changes for a track and returns an error to show, if any.
pub type SaveMetadata =
    Rc<dyn Fn(&LibraryTrack, MetadataForm, Option<Picture>, &mut App) -> Result<(), String>>;

const FIELDS: usize = 11;

pub struct MetadataDialog {
    track: LibraryTrack,
    inspected: Option<InspectedMetadata>,
    baseline: MetadataForm,
    form: MetadataForm,
    inputs: Vec<(MetadataField, gpui_kit::Entity<InputState>)>,
    picture: Option<(PathBuf, Picture)>,
    error: Option<String>,
    confirm_discard: bool,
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

    fn choose_image(&mut self, cx: &mut Context<Self>) {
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

    fn artwork_card(&self, editable: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let cover = self.track.artwork_file();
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
                .text_size(px(12.0))
                .text_color(theme::text_secondary())
                .child("No artwork")
                .into_any_element(),
        };
        div()
            .mb(px(16.0))
            .flex()
            .items_center()
            .gap(px(16.0))
            .rounded(px(20.0))
            .border_1()
            .border_color(theme::white(0.1))
            .bg(theme::white(0.035))
            .p(px(12.0))
            .child(
                div()
                    .size(px(96.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .rounded(px(16.0))
                    .bg(theme::white(0.1))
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
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child("Artwork"),
                    )
                    .child(
                        div()
                            .mt(px(4.0))
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(theme::text_secondary())
                            .child("Replace the embedded cover image for this track."),
                    )
                    .child(
                        div().mt(px(12.0)).flex().child(
                            Button::new("choose-image", "Choose Image")
                                .variant(ButtonVariant::Secondary)
                                .disabled(!editable)
                                .on_click(cx.listener(|this, _, _, cx| this.choose_image(cx))),
                        ),
                    ),
            )
    }

    fn field(&self, index: usize) -> impl IntoElement {
        let (field, input) = &self.inputs[index];
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(4.0))
            .text_size(px(12.0))
            .text_color(theme::text_secondary())
            .child(field.label())
            .child(
                div()
                    .h(px(36.0))
                    .flex()
                    .items_center()
                    .rounded(px(13.0))
                    .border_1()
                    .border_color(theme::white(0.1))
                    .bg(theme::white(0.045))
                    .child(
                        Input::new(input)
                            .appearance(false)
                            .w_full()
                            .h_full()
                            .px(px(12.0))
                            .text_size(px(13.0))
                            .text_color(theme::foreground()),
                    ),
            )
    }

    fn notice(text: String, error: bool) -> impl IntoElement {
        div()
            .mb(px(12.0))
            .rounded(px(16.0))
            .border_1()
            .px(px(12.0))
            .py(px(8.0))
            .text_size(px(12.0))
            .when(error, |notice| {
                notice
                    .border_color(theme::primary_alpha(0.3))
                    .bg(theme::primary_alpha(0.1))
                    .text_color(theme::primary())
            })
            .when(!error, |notice| {
                notice
                    .border_color(theme::white(0.1))
                    .bg(theme::white(0.04))
                    .text_color(theme::text_secondary())
            })
            .child(text)
    }

    fn tables(&self) -> Vec<AnyElement> {
        let track = &self.track;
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
                ("Common Tags", &inspected.common),
                ("Native Tags", &inspected.native),
            ] {
                tables.extend(section(title, rows.clone()).map(IntoElement::into_any_element));
            }
        }
        tables
    }

    /// Enters like any dialog; like Electron's, it has no exit of its own.
    fn discard_confirmation(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dialog = cx.entity_id();
        deferred(dialog_motion::overlay_motion(
            div()
                .id("discard-backdrop")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::black(0.4))
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.confirm_discard = false;
                        cx.notify();
                    }),
                )
                .child(dialog_motion::panel_motion(
                    div()
                        .w(px(390.0))
                        .rounded(px(28.0))
                        .border_1()
                        .border_color(theme::white(0.1))
                        .bg(theme::dialog_background())
                        .p(px(12.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .px(px(8.0))
                                .pt(px(4.0))
                                .child(
                                    div()
                                        .text_size(px(15.0))
                                        .line_height(px(24.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("Discard metadata changes?"),
                                )
                                .child(
                                    div()
                                        .mt(px(4.0))
                                        .text_size(px(13.0))
                                        .line_height(px(20.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme::text_secondary())
                                        .child(
                                            "You have unsaved metadata edits. Closing now will \
                                             discard them.",
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .mt(px(16.0))
                                .px(px(8.0))
                                .pb(px(4.0))
                                .flex()
                                .justify_end()
                                .gap(px(8.0))
                                .child(
                                    Button::new("keep-editing", "Keep Editing")
                                        .variant(ButtonVariant::Ghost)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.confirm_discard = false;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("discard", "Discard Changes")
                                        .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                                ),
                        ),
                    dialog,
                    false,
                    cx,
                )),
            dialog,
            false,
        ))
        .with_priority(3)
    }
}

impl Render for MetadataDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editable = can_save(&self.track.path);
        let viewport = f32::from(window.viewport_size().height);
        let mut grid = div().flex().flex_col().gap(px(12.0));
        for pair in (0..MetadataField::GRID.len()).collect::<Vec<_>>().chunks(2) {
            grid = grid.child(
                div()
                    .flex()
                    .gap(px(12.0))
                    .children(pair.iter().map(|&index| self.field(index))),
            );
        }
        let header = div()
            .mb(px(16.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Metadata"),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.0))
                            .text_color(theme::text_secondary())
                            .child(SharedString::from(self.track.title.clone())),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        Button::new("metadata-cancel", "Cancel")
                            .variant(ButtonVariant::Ghost)
                            .size(crate::widgets::button::ButtonSize::Small)
                            .on_click(cx.listener(|this, _, _, cx| this.request_close(cx))),
                    )
                    .child(
                        Button::new("metadata-save", "Save")
                            .size(crate::widgets::button::ButtonSize::Small)
                            .disabled(!editable)
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    ),
            );
        let body = div()
            .id("metadata-body")
            .max_h(px(viewport * 0.64))
            .overflow_y_scroll()
            .pr(px(4.0))
            .when(!editable, |body| {
                body.child(Self::notice(SAVE_UNSUPPORTED.into(), false))
            })
            .children(self.error.clone().map(|error| Self::notice(error, true)))
            .child(self.artwork_card(editable, cx))
            .child(grid)
            .child(div().mt(px(12.0)).flex().child(self.field(FIELDS - 1)))
            .children(self.tables());
        let panel = div()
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
            .max_w(px(672.0))
            .max_h(px(viewport * 0.84))
            .overflow_hidden()
            .rounded(px(32.0))
            .border_1()
            .border_color(theme::white(0.1))
            .bg(theme::dialog_background())
            .p(px(16.0))
            .shadow_2xl()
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
            .px(px(20.0))
            .bg(theme::black(0.4))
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
