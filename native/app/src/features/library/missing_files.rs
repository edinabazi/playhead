//! Missing-file relinker dialog: finds local library tracks whose files moved or vanished on
//! disk, and relinks them in place (by single file or batch folder scan) without losing playlists,
//! favorites, tags, hot cues, or play history.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::{
    div, prelude::*, px, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    IntoElement, KeyDownEvent, ParentElement, PathPromptOptions, Render, SharedString, Styled,
    Task, Window,
};
use playhead_model::actions::Tone;
use playhead_model::records::LibraryTrack;

use crate::stores::{LibraryStore, PlaybackStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::modal::{self, CloseHandler, Frame};
use crate::widgets::{Button, ButtonVariant, Icon, IconButton};

const WIDTH: f32 = 680.0;
const CHROME_HEIGHT: f32 = 200.0;
const MIN_LIST_HEIGHT: f32 = 120.0;
const ACTION: f32 = 24.0;
const ACTION_ICON: f32 = 12.0;

pub struct MissingFilesDialog {
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    missing: Vec<LibraryTrack>,
    scanning: bool,
    relinking: bool,
    focus: FocusHandle,
    _task: Option<Task<()>>,
}

impl EventEmitter<DismissEvent> for MissingFilesDialog {}

impl Focusable for MissingFilesDialog {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

fn is_remote_path(path: &str) -> bool {
    path.starts_with("http://")
        || path.starts_with("https://")
        || path.starts_with("smb://")
        || path.starts_with("soundcloud:")
}

/// Recursively collects all file paths under `root`, indexed by lowercased filename.
fn index_folder_files(root: &Path) -> HashMap<String, Vec<PathBuf>> {
    let mut map: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                stack.push(path);
            } else if ft.is_file() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    map.entry(name.to_ascii_lowercase()).or_default().push(path);
                }
            }
        }
    }
    map
}

/// Matches missing tracks against files found in `root`, preferring a candidate whose parent
/// folder name matches the original parent folder name when multiple files share a filename.
fn match_missing_in_folder(
    missing: &[(String, String)],
    root: &Path,
) -> Vec<(String, String)> {
    let index = index_folder_files(root);
    let mut matched = Vec::new();
    for (id, old_path) in missing {
        let old = Path::new(old_path);
        let Some(name) = old
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_ascii_lowercase)
        else {
            continue;
        };
        let Some(candidates) = index.get(&name) else {
            continue;
        };
        let old_parent = old
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(str::to_ascii_lowercase);
        let chosen = candidates
            .iter()
            .find(|cand| {
                old_parent.is_some()
                    && cand
                        .parent()
                        .and_then(|p| p.file_name())
                        .and_then(|n| n.to_str())
                        .map(str::to_ascii_lowercase)
                        == old_parent
            })
            .or_else(|| candidates.first());
        if let Some(new_path) = chosen {
            matched.push((id.clone(), new_path.to_string_lossy().into_owned()));
        }
    }
    matched
}

impl MissingFilesDialog {
    pub fn new(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut this = Self {
            library,
            playback,
            missing: Vec::new(),
            scanning: true,
            relinking: false,
            focus,
            _task: None,
        };
        this.scan(cx);
        this
    }

    fn scan(&mut self, cx: &mut Context<Self>) {
        self.scanning = true;
        cx.notify();
        let db = self.library.read(cx).search_db().clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let missing_tracks = cx
                .background_executor()
                .spawn(async move {
                    let all = db.read(|store| store.all_track_paths()).unwrap_or_default();
                    let missing_ids: Vec<String> = all
                        .into_iter()
                        .filter(|(_, path)| !is_remote_path(path) && !Path::new(path).exists())
                        .map(|(id, _)| id)
                        .collect();
                    if missing_ids.is_empty() {
                        return Vec::new();
                    }
                    db.read(|store| store.tracks_by_ids(&missing_ids))
                        .unwrap_or_default()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.missing = missing_tracks;
                this.scanning = false;
                cx.notify();
            });
        }));
    }

    fn locate_folder(&mut self, cx: &mut Context<Self>) {
        if self.relinking || self.missing.is_empty() {
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Select folder containing moved audio files".into()),
        });
        let targets: Vec<(String, String)> = self
            .missing
            .iter()
            .map(|t| (t.id.clone(), t.path.clone()))
            .collect();
        self._task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(root) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.relinking = true;
                cx.notify();
            });
            let pairs = cx
                .background_executor()
                .spawn(async move { match_missing_in_folder(&targets, &root) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.relinking = false;
                if pairs.is_empty() {
                    this.library.update(cx, |library, cx| {
                        library.toast(
                            "No matching files found in that folder.".to_string(),
                            Tone::Info,
                            cx,
                        );
                    });
                    cx.notify();
                    return;
                }
                let relinked = this
                    .library
                    .update(cx, |library, cx| library.relink_tracks(&pairs, cx));
                let relinked_ids: std::collections::HashSet<&str> =
                    pairs.iter().map(|(id, _)| id.as_str()).collect();
                this.missing
                    .retain(|track| !relinked_ids.contains(track.id.as_str()));
                let msg = if relinked == 1 {
                    "Relinked 1 track.".to_string()
                } else {
                    format!("Relinked {relinked} tracks.")
                };
                this.library.update(cx, |library, cx| {
                    library.toast(msg, Tone::Success, cx);
                });
                cx.notify();
            });
        }));
    }

    fn locate_single(&mut self, track_id: String, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Locate moved audio file".into()),
        });
        self._task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let new_path = path.to_string_lossy().into_owned();
            let _ = this.update(cx, |this, cx| {
                let count = this.library.update(cx, |library, cx| {
                    library.relink_tracks(&[(track_id.clone(), new_path)], cx)
                });
                if count > 0 {
                    this.missing.retain(|track| track.id != track_id);
                    this.library.update(cx, |library, cx| {
                        library.toast("Track relinked.".to_string(), Tone::Success, cx);
                    });
                }
                cx.notify();
            });
        }));
    }

    fn remove_tracks(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        let count = ids.len();
        self.playback
            .update(cx, |playback, cx| playback.forget(&ids, cx));
        self.library.update(cx, |library, cx| {
            library.delete_tracks_from_library(&ids, cx);
            let msg = if count == 1 {
                "Removed 1 missing track from library.".to_string()
            } else {
                format!("Removed {count} missing tracks from library.")
            };
            library.toast(msg, Tone::Success, cx);
        });
        let set: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
        self.missing.retain(|t| !set.contains(t.id.as_str()));
        cx.notify();
    }

    fn track_row(&self, track: &LibraryTrack, cx: &mut Context<Self>) -> impl IntoElement {
        let locate_id = track.id.clone();
        let remove_id = track.id.clone();
        div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_3))
            .px(px(theme::SPACE_6))
            .py(px(theme::SPACE_3))
            .border_b_1()
            .border_color(theme::hairline())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .truncate()
                            .text_style(TextStyle::BodyMedium)
                            .text_color(theme::ink())
                            .child(format!(
                                "{} — {}",
                                track.display_artist(),
                                track.display_title()
                            )),
                    )
                    .child(
                        div()
                            .truncate()
                            .font_family(theme::mono_family())
                            .text_style(TextStyle::Caption)
                            .text_color(theme::muted())
                            .child(track.path.clone()),
                    ),
            )
            .child(
                IconButton::new(
                    SharedString::from(format!("locate-{}", track.id)),
                    Icon::FolderSearch,
                )
                .size(ACTION)
                .icon_size(ACTION_ICON)
                .title("Locate moved file…")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.locate_single(locate_id.clone(), cx)
                })),
            )
            .child(
                IconButton::new(
                    SharedString::from(format!("remove-missing-{}", track.id)),
                    Icon::Trash,
                )
                .size(ACTION)
                .icon_size(ACTION_ICON)
                .title("Remove from library")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.remove_tracks(vec![remove_id.clone()], cx)
                })),
            )
    }
}

impl Render for MissingFilesDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let close: CloseHandler = Rc::new(move |_, cx| {
            this.update(cx, |_, cx| cx.emit(DismissEvent)).ok();
        });
        let summary = if self.scanning {
            "Checking local files on disk…".to_string()
        } else if self.relinking {
            "Scanning selected folder for matches…".to_string()
        } else if self.missing.is_empty() {
            "All local library files are accounted for.".to_string()
        } else if self.missing.len() == 1 {
            "1 track could not be found at its saved path. Relink it to keep playlists and hot cues intact.".to_string()
        } else {
            format!(
                "{} tracks could not be found at their saved paths. Relink a folder to keep playlists and hot cues intact.",
                self.missing.len()
            )
        };
        let max_height = f32::from(window.viewport_size().height) * 0.8 - CHROME_HEIGHT;
        let rows: Vec<_> = self
            .missing
            .iter()
            .map(|track| self.track_row(track, cx))
            .collect();
        let has_missing = !self.missing.is_empty() && !self.scanning && !self.relinking;
        let all_ids: Vec<String> = self.missing.iter().map(|t| t.id.clone()).collect();
        let panel = div()
            .track_focus(&self.focus)
            .key_context("Dialog")
            .capture_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(DismissEvent);
                }
            }))
            .child(modal::header("Missing files", summary, close.clone()))
            .when(!rows.is_empty(), |panel| {
                panel.child(
                    modal::body()
                        .id("missing-files-list")
                        .max_h(px(max_height.max(MIN_LIST_HEIGHT)))
                        .overflow_y_scroll()
                        .child(
                            div()
                                .rounded(px(theme::RADIUS_MD))
                                .border_1()
                                .border_color(theme::hairline())
                                .bg(theme::card())
                                .overflow_hidden()
                                .children(rows),
                        ),
                )
            })
            .when(has_missing, |panel| {
                panel.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(theme::SPACE_3))
                        .px(px(theme::SPACE_8))
                        .py(px(theme::SPACE_6))
                        .border_t_1()
                        .border_color(theme::hairline())
                        .child(
                            Button::new("remove-all-missing", "Remove all missing")
                                .variant(ButtonVariant::Danger)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.remove_tracks(all_ids.clone(), cx)
                                })),
                        )
                        .child(
                            Button::new("relink-folder", "Locate folder…")
                                .variant(ButtonVariant::Primary)
                                .leading(Icon::FolderSearch)
                                .on_click(cx.listener(|this, _, _, cx| this.locate_folder(cx))),
                        ),
                )
            });
        modal::modal(Frame::dialog(WIDTH), panel, close, cx.entity_id(), cx)
    }
}
