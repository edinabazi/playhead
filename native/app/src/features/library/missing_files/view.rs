//! What the Missing files dialog draws: a note per unplugged drive, a card per folder the files
//! went missing from (with Locate for that folder and a row per track), and the footer.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, AnyElement, Context, DismissEvent, IntoElement, KeyDownEvent,
    ParentElement, Render, SharedString, Styled, Window,
};
use playhead_model::records::LibraryTrack;

use super::{folder_of, MissingFilesDialog};
use crate::features::library::file_paths::{file_name, offline_volume, short_folder};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::button::ButtonSize;
use crate::widgets::icon::icon;
use crate::widgets::modal::{self, CloseHandler, Frame};
use crate::widgets::{Button, ButtonVariant, Icon, IconButton};

const WIDTH: f32 = 720.0;
const CHROME_HEIGHT: f32 = 200.0;
const MIN_LIST_HEIGHT: f32 = 120.0;
const ACTION: f32 = 28.0;
const ACTION_ICON: f32 = 14.0;
/// Rows a folder card lists before "and N more".
const ROWS_SHOWN: usize = 40;

impl MissingFilesDialog {
    fn summary(&self) -> String {
        if self.scanning {
            "Checking every local file…".into()
        } else if self.relinking {
            "Looking for the files in that folder…".into()
        } else if self.missing.is_empty() {
            "Every local file is where the library expects it.".into()
        } else {
            let tracks = match self.missing.len() {
                1 => "1 track isn't".to_string(),
                n => format!("{n} tracks aren't"),
            };
            format!(
                "{tracks} where the library last saw it. Show Playhead where the files went and \
                 they keep their playlists, hot cues and history."
            )
        }
    }

    fn track_row(&self, track: &LibraryTrack, cx: &mut Context<Self>) -> AnyElement {
        let (locate_id, remove_id) = (track.id.clone(), track.id.clone());
        let artist = track.display_artist();
        let detail = if artist.is_empty() {
            file_name(&track.path)
        } else {
            format!("{artist} · {}", file_name(&track.path))
        };
        div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_3))
            .px(px(theme::SPACE_6))
            .py(px(theme::SPACE_3))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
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
                    ),
            )
            .child(
                IconButton::new(
                    SharedString::from(format!("locate-{}", track.id)),
                    Icon::FolderSearch,
                )
                .size(ACTION)
                .icon_size(ACTION_ICON)
                .tooltip("Choose its file…")
                .on_click(
                    cx.listener(move |this, _, _, cx| this.locate_single(locate_id.clone(), cx)),
                ),
            )
            .child(
                IconButton::new(
                    SharedString::from(format!("remove-missing-{}", track.id)),
                    Icon::X,
                )
                .size(ACTION)
                .icon_size(ACTION_ICON)
                .tooltip("Remove from library")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.remove_tracks(vec![remove_id.clone()], cx)
                })),
            )
            .into_any_element()
    }

    fn folder_card(
        &self,
        folder: &str,
        tracks: &[&LibraryTrack],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let only = folder.to_string();
        let shown: Vec<AnyElement> = tracks
            .iter()
            .take(ROWS_SHOWN)
            .map(|track| self.track_row(track, cx))
            .collect();
        let hidden = tracks.len().saturating_sub(ROWS_SHOWN);
        let count = match tracks.len() {
            1 => "1 track".to_string(),
            n => format!("{n} tracks"),
        };
        let sample = tracks
            .first()
            .map(|track| track.path.as_str())
            .unwrap_or(folder);
        card()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::SPACE_5))
                    .px(px(theme::SPACE_6))
                    .pt(px(theme::SPACE_5))
                    .pb(px(theme::SPACE_4))
                    .border_b_1()
                    .border_color(theme::hairline())
                    .child(icon(Icon::Folder, 16.0, theme::muted()))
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
                                    .child(short_folder(sample)),
                            )
                            .child(
                                div()
                                    .text_style(TextStyle::Caption)
                                    .text_color(theme::muted())
                                    .child(count),
                            ),
                    )
                    .child(
                        Button::new(
                            SharedString::from(format!("locate-folder-{folder}")),
                            "Locate…",
                        )
                        .variant(ButtonVariant::Secondary)
                        .size(ButtonSize::Small)
                        .disabled(self.relinking)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.locate_folder(Some(only.clone()), cx)
                        })),
                    ),
            )
            .child(div().py(px(theme::SPACE_2)).children(shown))
            .when(hidden > 0, |card| {
                card.child(
                    div()
                        .px(px(theme::SPACE_6))
                        .pb(px(theme::SPACE_5))
                        .text_style(TextStyle::Caption)
                        .text_color(theme::faint())
                        .child(format!("and {hidden} more")),
                )
            })
            .into_any_element()
    }

    fn footer(&self, removable: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let remove_label = match (self.confirming_remove, removable) {
            (true, 1) => "Click Again to Remove 1 Track".to_string(),
            (true, n) => format!("Click Again to Remove {n} Tracks"),
            (false, 1) => "Remove 1 from Library…".to_string(),
            (false, n) => format!("Remove {n} from Library…"),
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme::SPACE_3))
            .mt(px(theme::SPACE_7))
            .child(div().when(removable > 0, |slot| {
                slot.child(
                    Button::new("remove-all-missing", remove_label)
                        .variant(if self.confirming_remove {
                            ButtonVariant::Danger
                        } else {
                            ButtonVariant::Tertiary
                        })
                        .disabled(self.relinking)
                        .on_click(cx.listener(|this, _, _, cx| this.remove_all(cx))),
                )
            }))
            .child(
                Button::new("relink-folder", "Locate Folder…")
                    .variant(ButtonVariant::Primary)
                    .leading(Icon::FolderSearch)
                    .disabled(self.relinking)
                    .on_click(cx.listener(|this, _, _, cx| this.locate_folder(None, cx))),
            )
    }
}

fn card() -> gpui_kit::Div {
    div()
        .flex_none()
        .rounded(px(theme::RADIUS_MD))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::card())
}

/// A drive that isn't plugged in: its tracks are fine, just out of reach.
fn offline_note(drive: &str, tracks: usize) -> AnyElement {
    let count = match tracks {
        1 => "1 track is".to_string(),
        n => format!("{n} tracks are"),
    };
    card()
        .flex()
        .items_start()
        .gap(px(theme::SPACE_5))
        .px(px(theme::SPACE_6))
        .py(px(theme::SPACE_5))
        .bg(theme::wash_tint())
        .child(div().pt(px(1.0)).child(icon(Icon::Info, 16.0, theme::muted())))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme::SPACE_1))
                .child(
                    div()
                        .text_style(TextStyle::BodyMedium)
                        .text_color(theme::ink())
                        .child(format!("“{drive}” isn’t connected")),
                )
                .child(
                    div()
                        .text_style(TextStyle::Caption)
                        .text_color(theme::muted())
                        .child(format!(
                            "{count} on it. Connect the drive and they play again; they’re never removed from here."
                        )),
                ),
        )
        .into_any_element()
}

impl Render for MissingFilesDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let close: CloseHandler = Rc::new(move |_, cx| {
            this.update(cx, |_, cx| cx.emit(DismissEvent)).ok();
        });
        let mut offline: BTreeMap<String, usize> = BTreeMap::new();
        let mut folders: BTreeMap<String, Vec<&LibraryTrack>> = BTreeMap::new();
        let missing = std::mem::take(&mut self.missing);
        for track in &missing {
            match offline_volume(&track.path) {
                Some(drive) => *offline.entry(drive).or_default() += 1,
                None => folders.entry(folder_of(track)).or_default().push(track),
            }
        }
        let mut sections: Vec<AnyElement> = offline
            .iter()
            .map(|(drive, count)| offline_note(drive, *count))
            .collect();
        sections.extend(
            folders
                .iter()
                .map(|(folder, tracks)| self.folder_card(folder, tracks, cx)),
        );
        let removable: usize = folders.values().map(Vec::len).sum();
        self.missing = missing;
        let max_height = f32::from(window.viewport_size().height) * 0.8 - CHROME_HEIGHT;
        let has_missing = !self.missing.is_empty() && !self.scanning;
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
                "Missing files",
                self.summary(),
                close.clone(),
            ))
            .when(!sections.is_empty(), |panel| {
                panel.child(
                    modal::body()
                        .id("missing-files-list")
                        .max_h(px(max_height.max(MIN_LIST_HEIGHT)))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(theme::SPACE_5))
                        .children(sections),
                )
            })
            .when(has_missing && removable > 0, |panel| {
                panel.child(self.footer(removable, cx))
            });
        modal::modal(Frame::dialog(WIDTH), panel, close, cx.entity_id(), cx)
    }
}
