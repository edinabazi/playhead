//! What the Lossless check dialog draws: progress or the result, a note on what the check can
//! and can't tell, and a row per suspect file.

use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, AnyElement, Context, DismissEvent, IntoElement, KeyDownEvent,
    ParentElement, Render, SharedString, Styled, Window,
};
use playhead_core::lossless_check::Verdict;
use playhead_model::records::LibraryTrack;

use super::LosslessCheckDialog;
use crate::features::library::file_paths::file_name;
use crate::features::library::lossless;
use crate::platform::file_manager_name;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::icon::icon;
use crate::widgets::modal::{self, CloseHandler, Frame};
use crate::widgets::{Icon, IconButton};

const WIDTH: f32 = 640.0;
const CHROME_HEIGHT: f32 = 220.0;
const MIN_LIST_HEIGHT: f32 = 120.0;
const ACTION: f32 = 28.0;
const ACTION_ICON: f32 = 14.0;

fn files(count: usize) -> String {
    match count {
        1 => "1 lossless file".into(),
        n => format!("{n} lossless files"),
    }
}

impl LosslessCheckDialog {
    fn summary(&self) -> String {
        if self.total == 0 {
            return "There are no lossless files in the library to check.".into();
        }
        if self.scanning {
            return format!("Checked {} of {}…", self.checked, files(self.total));
        }
        let unreadable = match self.unreadable {
            0 => String::new(),
            1 => " 1 couldn't be read.".into(),
            n => format!(" {n} couldn't be read."),
        };
        match self.suspects.len() {
            0 => format!(
                "All {} look genuinely lossless.{unreadable}",
                files(self.checked)
            ),
            1 => format!(
                "Checked {}. 1 looks like it was made from a lossy file.{unreadable}",
                files(self.checked)
            ),
            n => format!(
                "Checked {}. {n} look like they were made from lossy files.{unreadable}",
                files(self.checked)
            ),
        }
    }

    fn suspect_row(&self, track: &LibraryTrack, verdict: Verdict, first: bool) -> AnyElement {
        let (id, path) = (track.id.clone(), track.path.clone());
        let playback = self.playback.clone();
        let artist = track.display_artist();
        let detail = if artist.is_empty() {
            file_name(&track.path)
        } else {
            format!("{artist} · {}", file_name(&track.path))
        };
        let action = |name: &str, glyph: Icon| {
            IconButton::new(SharedString::from(format!("ll-{name}-{}", track.id)), glyph)
                .size(ACTION)
                .icon_size(ACTION_ICON)
        };
        div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_5))
            .px(px(theme::SPACE_6))
            .py(px(theme::SPACE_4))
            .when(!first, |row| {
                row.border_t_1().border_color(theme::hairline())
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(theme::SPACE_1))
                    .child(
                        div()
                            .truncate()
                            .text_style(TextStyle::Footnote)
                            .text_color(theme::ink())
                            .child(track.display_title().to_string()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_style(TextStyle::Caption)
                            .text_color(theme::faint())
                            .child(detail),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_style(TextStyle::Caption)
                            .text_color(theme::danger())
                            .child(lossless::sentence(verdict).unwrap_or_default()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .child(action("play", Icon::Play).tooltip("Preview").on_click(
                        move |_, _, cx| {
                            playback.update(cx, |playback, cx| {
                                playback.play_from_list(&id, vec![id.clone()], cx)
                            })
                        },
                    ))
                    .child(
                        action("show", Icon::FolderSearch)
                            .tooltip(format!("Show in {}", file_manager_name()))
                            .on_click(move |_, _, cx| cx.reveal_path(std::path::Path::new(&path))),
                    ),
            )
            .into_any_element()
    }
}

/// What the check looks at, and what it can't tell apart.
fn note() -> AnyElement {
    div()
        .flex()
        .items_start()
        .gap(px(theme::SPACE_5))
        .px(px(theme::SPACE_6))
        .py(px(theme::SPACE_5))
        .rounded(px(theme::RADIUS_MD))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::wash_tint())
        .child(div().pt(px(1.0)).child(icon(Icon::Info, 16.0, theme::muted())))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_style(TextStyle::Caption)
                .text_color(theme::muted())
                .child(
                    "A lossy encoder throws away the highest frequencies, and saving the result as \
                     FLAC or WAV doesn't bring them back. Files whose sound stops dead at one \
                     frequency are listed. It's a strong hint, not proof: a 320 kbps MP3 looks \
                     like the real thing, and some old or lo-fi recordings have no highs to begin \
                     with.",
                ),
        )
        .into_any_element()
}

impl Render for LosslessCheckDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let close: CloseHandler = Rc::new(move |_, cx| {
            this.update(cx, |_, cx| cx.emit(DismissEvent)).ok();
        });
        let rows: Vec<AnyElement> = self
            .suspects
            .iter()
            .enumerate()
            .map(|(index, (track, verdict))| self.suspect_row(track, *verdict, index == 0))
            .collect();
        let max_height = f32::from(window.viewport_size().height) * 0.8 - CHROME_HEIGHT;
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
                "Lossless check",
                self.summary(),
                close.clone(),
            ))
            .child(
                modal::body()
                    .id("lossless-check-list")
                    .max_h(px(max_height.max(MIN_LIST_HEIGHT)))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(theme::SPACE_5))
                    .when(self.total > 0, |body| body.child(note()))
                    .when(!rows.is_empty(), |body| {
                        body.child(
                            div()
                                .flex_none()
                                .rounded(px(theme::RADIUS_MD))
                                .border_1()
                                .border_color(theme::hairline())
                                .bg(theme::card())
                                .overflow_hidden()
                                .children(rows),
                        )
                    }),
            );
        modal::modal(Frame::dialog(WIDTH), panel, close, cx.entity_id(), cx)
    }
}
