//! The read-only Duplicate tracks dialog (`DuplicatesDialog.tsx`): groups of likely copies with
//! play and show-in-folder buttons. Removing files stays with the user.

use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    IntoElement, KeyDownEvent, ParentElement, Render, SharedString, Styled, Window,
};
use playhead_model::format;
use playhead_model::records::LibraryTrack;

use crate::platform::file_manager_name;
use crate::stores::{LibraryStore, PlaybackStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::modal::{self, CloseHandler, Frame};
use crate::widgets::{Icon, IconButton};

const WIDTH: f32 = 640.0;
/// The header and padding around the list, which takes the rest of 80 % of the window.
const CHROME_HEIGHT: f32 = 140.0;
const MIN_LIST_HEIGHT: f32 = 120.0;
/// A copy's play and show buttons.
const ACTION: f32 = 24.0;
const ACTION_ICON: f32 = 12.0;

pub struct DuplicatesDialog {
    groups: Vec<Vec<LibraryTrack>>,
    playback: Entity<PlaybackStore>,
    focus: FocusHandle,
}

impl EventEmitter<DismissEvent> for DuplicatesDialog {}

impl Focusable for DuplicatesDialog {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DuplicatesDialog {
    pub fn new(
        library: &Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let groups = library
            .read(cx)
            .store()
            .duplicate_groups()
            .unwrap_or_else(|error| {
                log::warn!("finding duplicates failed: {error}");
                Vec::new()
            });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            groups,
            playback,
            focus,
        }
    }

    fn track_line(&self, track: &LibraryTrack) -> impl IntoElement {
        let info = [
            track.audio_format.clone().unwrap_or_default(),
            format::duration(track.duration),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        let (id, path) = (track.id.clone(), track.path.clone());
        let playback = self.playback.clone();
        div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_3))
            .min_h(px(theme::CONTROL))
            .px(px(theme::SPACE_6))
            .text_style(TextStyle::Caption)
            .text_color(theme::muted())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(theme::mono_family())
                    .child(track.path.clone()),
            )
            .child(div().flex_none().child(info))
            .child(
                IconButton::new(SharedString::from(format!("play-{id}")), Icon::Play)
                    .size(ACTION)
                    .icon_size(ACTION_ICON)
                    .on_click(move |_, _, cx| {
                        playback.update(cx, |playback, cx| {
                            playback.play_from_list(&id, vec![id.clone()], cx)
                        })
                    }),
            )
            .child(
                IconButton::new(
                    SharedString::from(format!("show-{path}")),
                    Icon::FolderSearch,
                )
                .size(ACTION)
                .icon_size(ACTION_ICON)
                .title(format!("Show in {}", file_manager_name()))
                .on_click(move |_, _, cx| cx.reveal_path(std::path::Path::new(&path))),
            )
    }
}

impl Render for DuplicatesDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let close: CloseHandler = Rc::new(move |_, cx| {
            this.update(cx, |_, cx| cx.emit(DismissEvent)).ok();
        });
        let copies: usize = self.groups.iter().map(|group| group.len() - 1).sum();
        let summary = format::duplicates_summary(self.groups.len(), copies, file_manager_name());
        let max_height = f32::from(window.viewport_size().height) * 0.8 - CHROME_HEIGHT;
        // Each group is a card like a settings section: the song on top, a hairline, then
        // one line per copy.
        let groups = self.groups.iter().map(|group| {
            let first = &group[0];
            div()
                .flex_none()
                .rounded(px(theme::RADIUS_MD))
                .border_1()
                .border_color(theme::hairline())
                .bg(theme::card())
                .child(
                    div()
                        .px(px(theme::SPACE_6))
                        .pt(px(theme::SPACE_5))
                        .pb(px(theme::SPACE_4))
                        .text_style(TextStyle::BodyMedium)
                        .text_color(theme::ink())
                        .truncate()
                        .child(format!("{} — {}", first.artist, first.title)),
                )
                .child(
                    div()
                        .border_t_1()
                        .border_color(theme::hairline())
                        .py(px(theme::SPACE_3))
                        .flex()
                        .flex_col()
                        .children(group.iter().map(|track| self.track_line(track))),
                )
        });
        let panel = div()
            .track_focus(&self.focus)
            .key_context("Dialog")
            .capture_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(DismissEvent);
                }
            }))
            .child(modal::header("Duplicate tracks", summary, close.clone()))
            .child(
                modal::body()
                    .id("duplicate-groups")
                    .max_h(px(max_height.max(MIN_LIST_HEIGHT)))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(theme::SPACE_5))
                    .children(groups),
            );
        modal::modal(Frame::dialog(WIDTH), panel, close, cx.entity_id(), cx)
    }
}
