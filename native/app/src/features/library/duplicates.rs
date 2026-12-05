//! The Duplicate tracks dialog (`DuplicatesDialog.tsx`): groups of likely copies with
//! audio-quality comparison ("Best" indicator), playback preview, reveal in Finder, and
//! safe remove-from-library cleanup (never deletes files on disk).

use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, IntoElement, KeyDownEvent, ParentElement, Render, SharedString, Styled, Window,
};
use playhead_model::actions::Tone;
use playhead_model::format;
use playhead_model::records::LibraryTrack;

use crate::platform::file_manager_name;
use crate::stores::{LibraryStore, PlaybackStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::modal::{self, CloseHandler, Frame};
use crate::widgets::{Icon, IconButton};

const WIDTH: f32 = 680.0;
/// The header and padding around the list, which takes the rest of 80 % of the window.
const CHROME_HEIGHT: f32 = 140.0;
const MIN_LIST_HEIGHT: f32 = 120.0;
/// A copy's play, show, and remove buttons.
const ACTION: f32 = 24.0;
const ACTION_ICON: f32 = 12.0;

pub struct DuplicatesDialog {
    groups: Vec<Vec<LibraryTrack>>,
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    focus: FocusHandle,
}

impl EventEmitter<DismissEvent> for DuplicatesDialog {}

impl Focusable for DuplicatesDialog {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Ranks duplicate copies by audio fidelity so the highest-quality copy can be highlighted:
/// lossless > lossy, then bit depth, then sample rate, then file size.
fn quality_score(track: &LibraryTrack) -> (u8, u8, u32, u64) {
    let fmt = track
        .audio_format
        .as_deref()
        .unwrap_or("")
        .to_ascii_uppercase();
    let lossless = u8::from(matches!(
        fmt.as_str(),
        "FLAC" | "WAV" | "AIFF" | "AIF" | "ALAC" | "DSF" | "DFF" | "DSD"
    ));
    let bits = track.bit_depth.unwrap_or(0);
    let rate = track.sample_rate.map(|r| r.round() as u32).unwrap_or(0);
    let size = track.file_size.map(|s| s.max(0.0) as u64).unwrap_or(0);
    (lossless, bits, rate, size)
}

fn format_bytes(bytes: f64) -> String {
    if bytes >= 1024.0 * 1024.0 {
        format!("{:.1} MB", bytes / (1024.0 * 1024.0))
    } else if bytes >= 1024.0 {
        format!("{:.0} KB", bytes / 1024.0)
    } else {
        format!("{:.0} B", bytes)
    }
}

fn quality_summary(track: &LibraryTrack) -> String {
    let mut parts = Vec::new();
    if let Some(fmt) = track.audio_format.as_deref().filter(|s| !s.is_empty()) {
        parts.push(fmt.to_string());
    }
    if let Some(bits) = track.bit_depth.filter(|&b| b > 1) {
        parts.push(format!("{bits}-bit"));
    }
    if let Some(sr) = track.sample_rate.filter(|&r| r > 0.0) {
        parts.push(format::sample_rate(sr));
    }
    if let Some(size) = track.file_size.filter(|&s| s > 0.0) {
        parts.push(format_bytes(size));
    }
    if parts.is_empty() {
        parts.push(format::duration(track.duration));
    }
    parts.join(" · ")
}

impl DuplicatesDialog {
    pub fn new(
        library: &Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut groups = library
            .read(cx)
            .store()
            .duplicate_groups()
            .unwrap_or_else(|error| {
                log::warn!("finding duplicates failed: {error}");
                Vec::new()
            });
        for group in &mut groups {
            group.sort_by_key(|track| std::cmp::Reverse(quality_score(track)));
        }
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            groups,
            library: library.clone(),
            playback,
            focus,
        }
    }

    fn remove_copy(&mut self, track_id: &str, cx: &mut Context<Self>) {
        let id = track_id.to_string();
        self.playback
            .update(cx, |playback, cx| playback.forget(std::slice::from_ref(&id), cx));
        self.library.update(cx, |library, cx| {
            library.delete_tracks_from_library(std::slice::from_ref(&id), cx);
            library.toast(
                "Removed duplicate copy from library (file kept on disk).".to_string(),
                Tone::Success,
                cx,
            );
        });
        for group in &mut self.groups {
            group.retain(|track| track.id != id);
        }
        self.groups.retain(|group| group.len() > 1);
        cx.notify();
    }

    fn track_line(
        &self,
        track: &LibraryTrack,
        is_best: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let info = quality_summary(track);
        let (id, remove_id, path) = (track.id.clone(), track.id.clone(), track.path.clone());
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
            .when(is_best, |row| {
                row.child(
                    div()
                        .flex_none()
                        .px(px(theme::SPACE_2))
                        .py(px(1.0))
                        .rounded(px(theme::RADIUS_XS))
                        .bg(theme::wash_tint())
                        .text_size(px(10.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::brand())
                        .child("Best"),
                )
            })
            .child(div().flex_none().child(info))
            .child(
                IconButton::new(SharedString::from(format!("play-{id}")), Icon::Play)
                    .size(ACTION)
                    .icon_size(ACTION_ICON)
                    .title("Preview")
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
            .child(
                IconButton::new(
                    SharedString::from(format!("remove-{remove_id}")),
                    Icon::Trash,
                )
                .size(ACTION)
                .icon_size(ACTION_ICON)
                .title("Remove from library (keeps file on disk)")
                .on_click(cx.listener(move |this, _, _, cx| this.remove_copy(&remove_id, cx))),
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
        let groups_data = self.groups.clone();
        // Each group is a card like a settings section: the song on top, a hairline, then
        // one line per copy sorted from highest to lowest fidelity.
        let groups: Vec<_> = groups_data
            .iter()
            .map(|group| {
                let first = &group[0];
                let top_score = quality_score(first);
                let distinct_quality = group.iter().any(|t| quality_score(t) != top_score);
                let lines: Vec<_> = group
                    .iter()
                    .enumerate()
                    .map(|(index, track)| {
                        self.track_line(track, distinct_quality && index == 0, cx)
                    })
                    .collect();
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
                            .children(lines),
                    )
            })
            .collect();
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
