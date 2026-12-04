//! The read-only Duplicate tracks dialog (`DuplicatesDialog.tsx`): groups of likely copies with
//! play and show-in-folder buttons. Removing files stays with the user.

use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, IntoElement, KeyDownEvent, ParentElement, Render, SharedString, Styled, Window,
};
use playhead_model::format;
use playhead_model::records::LibraryTrack;

use crate::platform::file_manager_name;
use crate::stores::{LibraryStore, PlaybackStore};
use crate::theme;
use crate::widgets::modal::{self, CloseHandler, Frame};
use crate::widgets::{Icon, IconButton};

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
            .gap(px(8.0))
            .text_size(px(12.0))
            .text_color(theme::text_secondary())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(theme::mono_family())
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .child(track.path.clone()),
            )
            .child(div().flex_none().child(info))
            .child(
                IconButton::new(SharedString::from(format!("play-{id}")), Icon::Play)
                    .size(24.0)
                    .icon_size(12.0)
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
                .size(24.0)
                .icon_size(12.0)
                .tooltip(format!("Show in {}", file_manager_name()))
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
        let max_height = f32::from(window.viewport_size().height) * 0.8 - 140.0;
        let groups = self.groups.iter().map(|group| {
            let first = &group[0];
            div()
                .rounded(px(18.0))
                .border_1()
                .border_color(theme::white(0.1))
                .bg(theme::white(0.035))
                .p(px(12.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{} — {}", first.artist, first.title)),
                )
                .child(
                    div()
                        .mt(px(8.0))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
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
                div()
                    .id("duplicate-groups")
                    .mt(px(12.0))
                    .px(px(8.0))
                    .pb(px(4.0))
                    .max_h(px(max_height.max(120.0)))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .children(groups),
            );
        modal::modal(Frame::dialog(640.0), panel, close, cx.entity_id(), cx)
    }
}
