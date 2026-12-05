//! The Duplicate tracks dialog: one card per song with copies, its copies listed from the best
//! sounding down (lossless, then bit depth, sample rate, size). Each copy can be previewed,
//! shown in Finder or moved to the Trash, which takes it out of the library for good (a copy
//! only removed from the library would come back on the next rescan); "Keep best" trashes all
//! but the first. Where there is no Trash, copies can only be removed from the library.

use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, IntoElement, KeyDownEvent, ParentElement, Render, SharedString, Styled, Window,
};
use playhead_model::actions::Tone;
use playhead_model::format;
use playhead_model::records::LibraryTrack;

use super::file_paths::{file_name, short_folder};
use crate::platform::{file_manager_name, trash};
use crate::stores::{LibraryStore, PlaybackStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::button::ButtonSize;
use crate::widgets::modal::{self, CloseHandler, Frame};
use crate::widgets::{Button, ButtonVariant, Icon, IconButton};

const WIDTH: f32 = 720.0;
/// The header and padding around the list, which takes the rest of 80 % of the window.
const CHROME_HEIGHT: f32 = 140.0;
const MIN_LIST_HEIGHT: f32 = 120.0;
/// A copy's preview, show and trash buttons.
const ACTION: f32 = 28.0;
const ACTION_ICON: f32 = 14.0;
const BADGE_TEXT: f32 = 10.0;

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

/// Ranks copies by fidelity: lossless over lossy, then bit depth, sample rate and file size.
fn quality_score(track: &LibraryTrack) -> (u8, u8, u32, u64) {
    let format = track
        .audio_format
        .as_deref()
        .unwrap_or("")
        .to_ascii_uppercase();
    let lossless = u8::from(matches!(
        format.as_str(),
        "FLAC" | "WAV" | "AIFF" | "AIF" | "ALAC" | "DSF" | "DFF" | "DSD" | "WV" | "APE"
    ));
    let bits = track.bit_depth.unwrap_or(0);
    let rate = track
        .sample_rate
        .map(|rate| rate.round() as u32)
        .unwrap_or(0);
    let size = track
        .file_size
        .map(|size| size.max(0.0) as u64)
        .unwrap_or(0);
    (lossless, bits, rate, size)
}

fn format_bytes(bytes: f64) -> String {
    if bytes >= 1024.0 * 1024.0 {
        format!("{:.1} MB", bytes / (1024.0 * 1024.0))
    } else if bytes >= 1024.0 {
        format!("{:.0} KB", bytes / 1024.0)
    } else {
        format!("{bytes:.0} B")
    }
}

fn quality_summary(track: &LibraryTrack) -> String {
    let mut parts = Vec::new();
    if let Some(format) = track.audio_format.as_deref().filter(|s| !s.is_empty()) {
        parts.push(format.to_string());
    }
    if let Some(bits) = track.bit_depth.filter(|&bits| bits > 1) {
        parts.push(format!("{bits}-bit"));
    }
    if let Some(rate) = track.sample_rate.filter(|&rate| rate > 0.0) {
        parts.push(format::sample_rate(rate));
    }
    if let Some(size) = track.file_size.filter(|&size| size > 0.0) {
        parts.push(format_bytes(size));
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

    /// Moves each copy's file to the Trash (or, without one, only forgets it) and takes it out
    /// of the library. Copies whose file couldn't be trashed stay, with the reason in a toast.
    fn discard(&mut self, tracks: Vec<LibraryTrack>, cx: &mut Context<Self>) {
        let use_trash = trash::supported();
        let mut gone = Vec::new();
        let mut failed = None;
        for track in &tracks {
            if !use_trash {
                gone.push(track.id.clone());
                continue;
            }
            let path = std::path::Path::new(&track.path);
            // A file that is already gone only needs forgetting.
            match path.exists().then(|| trash::move_to_trash(path)) {
                Some(Err(error)) => failed = Some((file_name(&track.path), error)),
                _ => gone.push(track.id.clone()),
            }
        }
        if !gone.is_empty() {
            self.playback
                .update(cx, |playback, cx| playback.forget(&gone, cx));
        }
        let message = match (&failed, gone.len()) {
            (Some((name, error)), _) => format!("Couldn't move “{name}” to the Trash: {error}"),
            (None, 1) if use_trash => {
                format!("Moved “{}” to the Trash", file_name(&tracks[0].path))
            }
            (None, n) if use_trash => format!("Moved {n} copies to the Trash"),
            (None, 1) => "Removed the copy from the library".to_string(),
            (None, n) => format!("Removed {n} copies from the library"),
        };
        let tone = if failed.is_some() {
            Tone::Error
        } else {
            Tone::Success
        };
        let ids = gone.clone();
        self.library.update(cx, |library, cx| {
            library.delete_tracks_from_library(&ids, cx);
            library.toast(message, tone, cx);
        });
        for group in &mut self.groups {
            group.retain(|track| !gone.contains(&track.id));
        }
        self.groups.retain(|group| group.len() > 1);
        cx.notify();
    }

    fn copy_row(
        &self,
        track: &LibraryTrack,
        best: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (id, path) = (track.id.clone(), track.path.clone());
        let discarded = track.clone();
        let playback = self.playback.clone();
        let (discard_icon, discard_tip) = if trash::supported() {
            (Icon::Trash, "Move to Trash".to_string())
        } else {
            (
                Icon::X,
                "Remove from library (a rescan adds it back)".to_string(),
            )
        };
        let action = |name: &str, icon: Icon| {
            IconButton::new(SharedString::from(format!("dup-{name}-{}", track.id)), icon)
                .size(ACTION)
                .icon_size(ACTION_ICON)
        };
        div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_5))
            .px(px(theme::SPACE_6))
            .py(px(theme::SPACE_4))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::SPACE_3))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_style(TextStyle::Footnote)
                                    .text_color(theme::ink())
                                    .child(file_name(&track.path)),
                            )
                            .when(best, |line| line.child(best_badge())),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_style(TextStyle::Caption)
                            .text_color(theme::faint())
                            .child(short_folder(&track.path)),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .text_style(TextStyle::Caption)
                    .text_color(if best { theme::ink() } else { theme::muted() })
                    .child(quality_summary(track)),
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
                    )
                    .child(
                        action("discard", discard_icon)
                            .tooltip(discard_tip)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.discard(vec![discarded.clone()], cx)
                            })),
                    ),
            )
    }

    fn group_card(
        &self,
        index: usize,
        group: &[LibraryTrack],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let first = &group[0];
        let top = quality_score(first);
        let differs = group.iter().any(|track| quality_score(track) != top);
        let rest: Vec<LibraryTrack> = group[1..].to_vec();
        let keep_label = if differs { "Keep Best" } else { "Keep One" };
        let artist = first.display_artist().to_string();
        let byline = if artist.is_empty() {
            format::duration(first.duration)
        } else {
            format!("{artist} · {}", format::duration(first.duration))
        };
        let rows: Vec<_> = group
            .iter()
            .enumerate()
            .map(|(row, track)| {
                self.copy_row(track, differs && row == 0, cx)
                    .into_any_element()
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
                    .flex()
                    .items_center()
                    .gap(px(theme::SPACE_5))
                    .px(px(theme::SPACE_6))
                    .pt(px(theme::SPACE_5))
                    .pb(px(theme::SPACE_4))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .text_style(TextStyle::BodyMedium)
                                    .text_color(theme::ink())
                                    .child(first.display_title().to_string()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_style(TextStyle::Caption)
                                    .text_color(theme::muted())
                                    .child(format!("{byline} · {} copies", group.len())),
                            ),
                    )
                    .child(
                        Button::new(SharedString::from(format!("dup-keep-{index}")), keep_label)
                            .variant(ButtonVariant::Secondary)
                            .size(ButtonSize::Small)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.discard(rest.clone(), cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .border_t_1()
                    .border_color(theme::hairline())
                    .flex()
                    .flex_col()
                    .children(rows),
            )
    }
}

fn best_badge() -> impl IntoElement {
    div()
        .flex_none()
        .px(px(theme::SPACE_2 + 1.0))
        .rounded(px(theme::RADIUS_XS))
        .bg(theme::alpha(theme::brand(), 0.16))
        .text_size(px(BADGE_TEXT))
        .line_height(px(16.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::brand())
        .child("BEST")
}

impl Render for DuplicatesDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let close: CloseHandler = Rc::new(move |_, cx| {
            this.update(cx, |_, cx| cx.emit(DismissEvent)).ok();
        });
        let copies: usize = self.groups.iter().map(|group| group.len() - 1).sum();
        let summary = format::duplicates_summary(self.groups.len(), copies, trash::supported());
        let max_height = f32::from(window.viewport_size().height) * 0.8 - CHROME_HEIGHT;
        let groups = self.groups.clone();
        let cards: Vec<_> = groups
            .iter()
            .enumerate()
            .map(|(index, group)| self.group_card(index, group, cx).into_any_element())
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
            .when(!cards.is_empty(), |panel| {
                panel.child(
                    modal::body()
                        .id("duplicate-groups")
                        .max_h(px(max_height.max(MIN_LIST_HEIGHT)))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(theme::SPACE_5))
                        .children(cards),
                )
            });
        modal::modal(Frame::dialog(WIDTH), panel, close, cx.entity_id(), cx)
    }
}
