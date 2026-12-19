//! The track list (`TrackList.tsx`): header plus a virtual list of rows paged in from the store.
//! Row actions that change the library run here; playback and dialogs go to the app as events.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::{
    div, px, uniform_list, AnimationExt, Context, ElementId, Entity, EventEmitter, IntoElement,
    ParentElement, Render, Styled, Subscription, Task, UniformListScrollHandle, Window,
};
use playhead_model::actions::{
    add_to_collection, remove_from_collection, toggle_favorite, CollectionKind,
};
use playhead_model::harmonic::{HarmonicMatchMode, HarmonicTarget, MatchStrength};
use playhead_model::list::DropEdge;
use playhead_model::motion::Transition;
use playhead_model::records::{SelectedSource, SourceType};
use playhead_model::settings::DoubleClick;
use playhead_model::source;
use playhead_model::track_list::{self, TrackColumn};

use super::empty;
use super::header::{HeaderAction, TrackListHeader};
use super::layout::ColumnLayout;
use super::row::{ActiveBarsSlot, TrackRow};
use crate::stores::{IntegrationsStore, LibraryStore, TrackListStore};
use crate::theme;
use crate::widgets::motion;

#[derive(Clone, Debug)]
pub enum RowAction {
    Play(String),
    PlayNext(Vec<String>),
    PlayLater(Vec<String>),
    ToggleFavorite(String),
    AddToPlaylist(Vec<String>, String),
    CreatePlaylist(Vec<String>),
    AddToTag(Vec<String>, String),
    CreateTag(Vec<String>),
    RemoveFromPlaylist(Vec<String>, String),
    RemoveFromTag(Vec<String>, String),
    RemoveCuePoints(String),
    ViewArtist(String),
    ViewAlbum(String),
    ShowInFolder(String),
    Metadata(Vec<String>),
    Spectrogram(String),
    ShowInList(String),
    SoundCloudRelated(String),
    AddToSoundCloudPlaylist(Vec<String>, String),
    CreateSoundCloudPlaylist(Vec<String>),
    RemoveFromSoundCloudPlaylist(Vec<String>, String),
    OpenExternal(String),
}

/// What the list hands to the app: playback, the queue and the metadata editor.
pub enum TrackListEvent {
    /// Play this track, with the list in its current order as the queue.
    Play {
        id: String,
        list: Vec<String>,
    },
    PlayNext(Vec<String>),
    PlayLater(Vec<String>),
    Metadata(Vec<String>),
    /// Draw one file's spectrogram.
    Spectrogram(String),
    /// Bring a track into view in the list, switching to its folder or the library if needed.
    ShowInList(String),
    RemoveCuePoints(String),
    /// Remove several tracks from a playlist, after confirming.
    RemoveFromPlaylist {
        ids: Vec<String>,
        playlist_id: String,
    },
    /// Open the dialog to create a new playlist or tag containing `ids`.
    CreateCollection {
        kind: CollectionKind,
        ids: Vec<String>,
    },
    /// Open the dialog to create a new SoundCloud playlist containing `ids`.
    CreateSoundCloudPlaylist(Vec<String>),
}

pub struct TrackList {
    store: Entity<TrackListStore>,
    pub(super) library: Entity<LibraryStore>,
    pub(super) integrations: Entity<IntegrationsStore>,
    scroll: UniformListScrollHandle,
    active_track_id: Option<String>,
    playing: bool,
    /// The active row's last play/pause flip (a count and when), for its number/bars swap.
    play_swap: Option<(u64, f64)>,
    /// The title cell's width while another column's edge is dragged.
    title_width: Option<f32>,
    /// The row dragged tracks would land next to, while a playlist is reordered.
    pub(super) drop_target: Option<(String, DropEdge)>,
    /// Shared screen-space bounds of the active playing row's bars slot, painted by a sibling
    /// overlay in `PlayheadApp` so animating the bars never busts `TrackList`'s view cache (#82).
    active_bars: ActiveBarsSlot,
    /// One-shot timer that triggers a single re-render once `play_swap` finishes so the active
    /// row hands its bars slot over to the sibling overlay.
    play_swap_done: Option<Task<()>>,
    /// A track to reveal once a list that's still loading holds it, and until when to wait.
    pending_reveal: Option<(String, std::time::Instant)>,
    _observe: [Subscription; 3],
}

/// How long a reveal waits for a list that's still loading (a SoundCloud collection).
const REVEAL_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

impl EventEmitter<TrackListEvent> for TrackList {}

impl TrackList {
    pub fn new(store: Entity<TrackListStore>, cx: &mut Context<Self>) -> Self {
        let library = store.read(cx).library().clone();
        let integrations = store.read(cx).integrations().clone();
        let observe = [
            cx.observe(&store, |this, _, cx| {
                this.retry_pending_reveal(cx);
                cx.notify();
            }),
            cx.observe(&library, |_, _, cx| cx.notify()),
            cx.observe(&integrations, |_, _, cx| cx.notify()),
        ];
        Self {
            store,
            library,
            integrations,
            scroll: UniformListScrollHandle::new(),
            active_track_id: None,
            playing: false,
            play_swap: None,
            title_width: None,
            drop_target: None,
            active_bars: ActiveBarsSlot::default(),
            play_swap_done: None,
            pending_reveal: None,
            _observe: observe,
        }
    }

    /// The list in order and the first selected track, for the keyboard.
    pub fn ids_and_selection(&mut self, cx: &mut Context<Self>) -> (Vec<String>, Option<String>) {
        self.store.update(cx, |store, cx| {
            let selected = store.selected().first().cloned();
            (store.all_ids(cx).to_vec(), selected)
        })
    }

    /// Shared geometry slot for the sibling now-playing bars overlay in `PlayheadApp`.
    pub fn active_bars(&self) -> ActiveBarsSlot {
        self.active_bars.clone()
    }

    /// The playing track gets the bars in place of its number.
    pub fn set_playback(
        &mut self,
        active_track_id: Option<String>,
        playing: bool,
        cx: &mut Context<Self>,
    ) {
        if self.active_track_id != active_track_id || self.playing != playing {
            // Only a flip within the active row animates; a newly active row just appears.
            self.play_swap = (self.active_track_id == active_track_id && active_track_id.is_some())
                .then(|| {
                    let count = self.play_swap.map_or(0, |(count, _)| count) + 1;
                    (count, motion::now())
                });
            self.active_track_id = active_track_id;
            self.playing = playing;
            self.active_bars.clear();
            self.play_swap_done = if self.play_swap.is_some() && playing {
                Some(cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(620))
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.play_swap_done = None;
                        cx.notify();
                    });
                }))
            } else {
                None
            };
            cx.notify();
        }
    }

    pub fn set_harmonic_target(
        &mut self,
        target: Option<HarmonicTarget>,
        cx: &mut Context<Self>,
    ) {
        self.store
            .update(cx, |store, cx| store.set_harmonic_target(target, cx));
    }

    /// Selects the track that started playing; `scroll` also brings it into view (⌘J).
    /// Whether the list holds it.
    pub fn reveal(&mut self, track_id: &str, scroll: bool, cx: &mut Context<Self>) -> bool {
        let index = self
            .store
            .update(cx, |store, cx| store.select_only(track_id, cx));
        if let Some(index) = index.filter(|_| scroll) {
            self.scroll
                .scroll_to_item(index, gpui_kit::ScrollStrategy::Center);
        }
        index.is_some()
    }

    /// Reveals a track now, or as soon as the list (still loading) holds it, for a short while.
    pub fn reveal_when_loaded(&mut self, track_id: &str, cx: &mut Context<Self>) {
        self.pending_reveal = None;
        if !self.reveal(track_id, true, cx) {
            self.pending_reveal = Some((
                track_id.to_string(),
                std::time::Instant::now() + REVEAL_WAIT,
            ));
        }
    }

    fn retry_pending_reveal(&mut self, cx: &mut Context<Self>) {
        let Some((track_id, until)) = self.pending_reveal.clone() else {
            return;
        };
        if std::time::Instant::now() > until || self.reveal(&track_id, true, cx) {
            self.pending_reveal = None;
        }
    }

    /// Moves list selection by `delta` rows (↑/↓, ⇧↑/⇧↓) without changing playback, scrolling
    /// just enough to keep the selected row in view (OS Finder / file-list style).
    pub fn move_selection(
        &mut self,
        delta: isize,
        fallback_id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if let Some(index) = self
            .store
            .update(cx, |store, cx| store.move_selection(delta, fallback_id, cx))
        {
            self.scroll
                .scroll_to_item(index, gpui_kit::ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    pub fn select(
        &mut self,
        index: usize,
        track_id: &str,
        toggle: bool,
        extend: bool,
        cx: &mut Context<Self>,
    ) {
        self.store.update(cx, |store, cx| {
            store.click(index, track_id, toggle, extend, cx)
        });
    }

    /// A double-clicked row plays from there, plays next or joins the queue, as Settings ›
    /// Playback says.
    pub fn double_click(&mut self, id: String, cx: &mut Context<Self>) {
        let action = match self.library.read(cx).shell().settings.playback.double_click {
            DoubleClick::PlayFromHere => RowAction::Play(id),
            DoubleClick::PlayNext => RowAction::PlayNext(vec![id]),
            DoubleClick::AddToQueue => RowAction::PlayLater(vec![id]),
        };
        self.run(action, cx);
    }

    pub fn run(&mut self, action: RowAction, cx: &mut Context<Self>) {
        let library = self.library.clone();
        let edit = |cx: &mut Context<Self>,
                    change: Box<
            dyn FnOnce(&mut playhead_model::shell::LibraryShell) -> playhead_model::actions::Change,
        >| {
            library.update(cx, |library, cx| library.update(cx, change));
        };
        let artist = matches!(action, RowAction::ViewArtist(_));
        match action {
            RowAction::Play(id) => {
                let list = self
                    .store
                    .update(cx, |store, cx| store.all_ids(cx).to_vec());
                cx.emit(TrackListEvent::Play { id, list })
            }
            RowAction::PlayNext(ids) => cx.emit(TrackListEvent::PlayNext(ids)),
            RowAction::PlayLater(ids) => cx.emit(TrackListEvent::PlayLater(ids)),
            RowAction::Metadata(ids) => cx.emit(TrackListEvent::Metadata(ids)),
            RowAction::Spectrogram(id) => cx.emit(TrackListEvent::Spectrogram(id)),
            RowAction::ShowInList(id) => cx.emit(TrackListEvent::ShowInList(id)),
            RowAction::RemoveCuePoints(id) => cx.emit(TrackListEvent::RemoveCuePoints(id)),
            RowAction::ToggleFavorite(id) => {
                let sc_track = self.integrations.read(cx).soundcloud_track(&id).cloned();
                let sync_sc = sc_track.is_some()
                    && self.integrations.read(cx).soundcloud().connected
                    && self.library.read(cx).shell().settings.soundcloud.like_sync_enabled;
                if let Some(track) = sc_track.filter(|_| sync_sc) {
                    let was_liked = self.library.read(cx).is_favorite(&id)
                        || self.integrations.read(cx).is_soundcloud_liked(&id);
                    let next_liked = !was_liked;
                    self.integrations.update(cx, |int, cx| {
                        int.sync_soundcloud_like(track, next_liked, cx);
                    });
                    // Keep local favorites aligned when unliking a track that was also locally loved.
                    if !next_liked && self.library.read(cx).is_favorite(&id) {
                        edit(cx, Box::new(move |shell| toggle_favorite(shell, &id)));
                    }
                } else {
                    edit(cx, Box::new(move |shell| toggle_favorite(shell, &id)));
                }
            }
            RowAction::SoundCloudRelated(id) => {
                if let Some(track) = self.integrations.read(cx).soundcloud_track(&id).cloned() {
                    self.integrations.update(cx, |int, cx| {
                        int.start_soundcloud_station(track, false, cx);
                    });
                }
            }
            RowAction::AddToSoundCloudPlaylist(ids, cid) => {
                self.integrations.update(cx, |int, cx| {
                    int.add_tracks_to_soundcloud_playlist(ids, cid, cx);
                });
            }
            RowAction::CreateSoundCloudPlaylist(ids) => {
                cx.emit(TrackListEvent::CreateSoundCloudPlaylist(ids));
            }
            RowAction::RemoveFromSoundCloudPlaylist(ids, cid) => {
                self.integrations.update(cx, |int, cx| {
                    int.remove_tracks_from_soundcloud_playlist(cid, ids, cx);
                });
            }
            RowAction::OpenExternal(url) => cx.open_url(&url),
            RowAction::AddToPlaylist(ids, id) => edit(
                cx,
                Box::new(move |shell| {
                    add_to_collection(shell, CollectionKind::Playlist, &id, &ids)
                }),
            ),
            RowAction::CreatePlaylist(ids) => cx.emit(TrackListEvent::CreateCollection {
                kind: CollectionKind::Playlist,
                ids,
            }),
            RowAction::AddToTag(ids, id) => edit(
                cx,
                Box::new(move |shell| add_to_collection(shell, CollectionKind::Tag, &id, &ids)),
            ),
            RowAction::CreateTag(ids) => cx.emit(TrackListEvent::CreateCollection {
                kind: CollectionKind::Tag,
                ids,
            }),
            // Several tracks ask first, as in Electron; the root shows the confirmation.
            RowAction::RemoveFromPlaylist(ids, id) if ids.len() > 1 => {
                cx.emit(TrackListEvent::RemoveFromPlaylist {
                    ids,
                    playlist_id: id,
                })
            }
            RowAction::RemoveFromPlaylist(ids, id) => edit(
                cx,
                Box::new(move |shell| {
                    remove_from_collection(shell, CollectionKind::Playlist, &id, &ids)
                }),
            ),
            RowAction::RemoveFromTag(ids, id) => edit(
                cx,
                Box::new(move |shell| {
                    remove_from_collection(shell, CollectionKind::Tag, &id, &ids)
                }),
            ),
            RowAction::ViewArtist(id) | RowAction::ViewAlbum(id) => {
                let track = self.library.read(cx).store().track(&id).ok().flatten();
                if let Some(track) = track {
                    let source = if artist {
                        SelectedSource::new(
                            SourceType::LibraryArtist,
                            Some(source::artist_id(&track)),
                        )
                    } else {
                        SelectedSource::new(
                            SourceType::LibraryAlbum,
                            Some(source::album_id(&track)),
                        )
                    };
                    self.library
                        .update(cx, |library, cx| library.select(source, cx));
                }
            }
            RowAction::ShowInFolder(id) => {
                if let Ok(Some(track)) = self.library.read(cx).store().track(&id) {
                    cx.reveal_path(std::path::Path::new(&track.path));
                }
            }
        }
    }

    pub fn header(&mut self, action: HeaderAction, cx: &mut Context<Self>) {
        if matches!(action, HeaderAction::CycleHarmonicMatch) {
            self.store
                .update(cx, |store, cx| store.cycle_harmonic_mode(cx));
            let mode = match self.store.read(cx).harmonic_mode() {
                HarmonicMatchMode::Off => "off",
                HarmonicMatchMode::Highlight => "highlight",
                HarmonicMatchMode::Filter => "filter",
            };
            crate::telemetry::track(
                &self.library,
                "harmonic_match_cycled",
                crate::telemetry::props([("mode", serde_json::Value::from(mode))]),
                cx,
            );
            self.scroll.scroll_to_item(0, gpui_kit::ScrollStrategy::Top);
            return;
        }
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| {
                let settings = &mut shell.settings.session.track_list;
                match action {
                    HeaderAction::Sort(column) => track_list::cycle_sort(settings, column),
                    HeaderAction::ClearSort => settings.sort = None,
                    HeaderAction::ToggleColumn(column) => {
                        track_list::toggle_column(settings, column)
                    }
                    HeaderAction::ToggleLikeButton => {
                        settings.show_like_button = !settings.show_like_button;
                    }
                    HeaderAction::ToggleMenuButton => {
                        settings.show_menu_button = !settings.show_menu_button;
                    }
                    HeaderAction::ResetColumns => track_list::reset_columns(settings),
                    HeaderAction::CycleHarmonicMatch => {}
                }
            })
        });
        let sort_changed = matches!(
            action,
            HeaderAction::Sort(_)
                | HeaderAction::ClearSort
                | HeaderAction::ToggleColumn(_)
                | HeaderAction::ResetColumns
        );
        if sort_changed {
            self.store.update(cx, |store, cx| store.reload(cx));
            self.scroll.scroll_to_item(0, gpui_kit::ScrollStrategy::Top);
        }
    }

    /// A column edge was dragged to `width`, or double-clicked (`None`).
    pub fn resize_column(
        &mut self,
        column: TrackColumn,
        width: Option<f32>,
        cx: &mut Context<Self>,
    ) {
        let settings = &self.library.read(cx).shell().settings.session.track_list;
        let unchanged = match width {
            Some(width) => {
                settings.widths.get(column.id()).copied()
                    == Some(f64::from(track_list::clamp_width(column, width)))
            }
            None => !settings.widths.contains_key(column.id()),
        };
        if unchanged {
            return;
        }
        let title = self.title_width;
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| {
                let settings = &mut shell.settings.session.track_list;
                track_list::set_column_width(settings, column, width, title);
            })
        });
    }

    pub fn note_title_width(&mut self, width: f32) {
        self.title_width = Some(width);
    }

    /// Track ids acted on by a row menu: the current selection if the row is part of it,
    /// otherwise just the row itself. Read lazily when the menu opens.
    pub(super) fn selection_for(&self, track_id: &str, cx: &gpui_kit::App) -> Vec<String> {
        let store = self.store.read(cx);
        if store.is_selected(track_id) && store.selected().len() > 1 {
            store.selected().to_vec()
        } else {
            vec![track_id.to_string()]
        }
    }
}

impl Render for TrackList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.clear_drop_after_drag(window, cx);
        if !self.playing || self.active_track_id.is_none() {
            self.active_bars.clear();
        }
        let reorderable = self.reorderable_playlist(cx).is_some();
        let settings = self
            .library
            .read(cx)
            .shell()
            .settings
            .session
            .track_list
            .clone();
        // `TrackList.tsx` keys its rows by sort, so they fade in over 0.14 s on every sort.
        let (count, harmonic_mode, harmonic_target) = {
            let store = self.store.read(cx);
            (
                store.len(),
                store.harmonic_mode(),
                store.harmonic_target().cloned(),
            )
        };
        let layout = Rc::new(ColumnLayout::new(&settings, count));
        let rows_key = ElementId::Name(
            format!("track-rows-{:?}-{harmonic_mode:?}", settings.sort).into(),
        );
        let header = TrackListHeader {
            layout: layout.clone(),
            settings,
            harmonic_mode,
            harmonic_target: harmonic_target.clone(),
            list: cx.entity(),
        };
        let base_menu = self.menu_base(cx);
        let body = if count == 0 {
            self.active_bars.clear();
            let message = if self.store.read(cx).is_loading(cx) {
                "Loading SoundCloud tracks…".to_string()
            } else if harmonic_mode == HarmonicMatchMode::Filter {
                match harmonic_target.as_ref() {
                    Some(target) => format!("No tracks match {} (±6%).", target.summary()),
                    None => "No tracks match the current song.".to_string(),
                }
            } else {
                "No tracks here yet. Start by adding something.".to_string()
            };
            empty::empty_state(&message).into_any_element()
        } else {
            let rows = uniform_list(
                "track-rows",
                count,
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    this.store
                        .update(cx, |store, cx| store.ensure_range(range.clone(), cx));
                    let list = cx.entity();
                    let store = this.store.read(cx);
                    let library = this.library.read(cx);
                    let integrations = this.integrations.read(cx);
                    let shell = library.shell();
                    let sc_like_sync = shell.settings.soundcloud.like_sync_enabled
                        && integrations.soundcloud().connected;
                    let selection_arc = store.selected_arc();
                    let mut saw_active = false;
                    let built: Vec<TrackRow> = range
                        .filter_map(|index| {
                            let track = store.track_at(index)?.clone();
                            let active = this.active_track_id.as_deref() == Some(track.id.as_str());
                            if active {
                                saw_active = true;
                            }
                            let selected = store.is_selected(&track.id);
                            let drag_ids: std::sync::Arc<[String]> =
                                if selected && selection_arc.len() > 1 {
                                    selection_arc.clone()
                                } else {
                                    std::sync::Arc::from([track.id.clone()])
                                };
                            let mut menu = base_menu.clone();
                            menu.track_id = track.id.clone();
                            menu.file_actions = !track.is_remote();
                            menu.is_soundcloud = track.is_soundcloud();
                            let favorite = layout.show_like_button
                                && (library.is_favorite(&track.id)
                                    || (sc_like_sync
                                        && track.is_soundcloud()
                                        && integrations.is_soundcloud_liked(&track.id)));
                            let drop_edge = this
                                .drop_target
                                .as_ref()
                                .filter(|(target, _)| *target == track.id)
                                .map(|(_, edge)| *edge);
                            let musical_key = shell.track_keys.get(&track.id).cloned();
                            let (harmonic_match, bpm_matched, key_matched) =
                                match harmonic_target.as_ref().filter(|_| {
                                    harmonic_mode != HarmonicMatchMode::Off
                                }) {
                                    Some(target) => (
                                        target.evaluate(track.bpm, musical_key.as_deref()),
                                        target.bpm_matches(track.bpm),
                                        target.key_matches(musical_key.as_deref()),
                                    ),
                                    None => (MatchStrength::None, false, false),
                                };
                            Some(TrackRow {
                                index,
                                reorderable,
                                drop_edge,
                                active,
                                play_swap: this.play_swap,
                                playing: this.playing,
                                active_bars: this.active_bars.clone(),
                                selected,
                                favorite,
                                harmonic_mode,
                                harmonic_match,
                                bpm_matched,
                                key_matched,
                                musical_key,
                                notation: shell.settings.dj.key_notation,
                                bpm_range: shell.settings.dj.bpm_range,
                                layout: layout.clone(),
                                list: list.clone(),
                                drag_ids,
                                menu,
                                track,
                            })
                        })
                        .collect();
                    if !saw_active {
                        this.active_bars.clear();
                    }
                    built
                }),
            )
            .track_scroll(&self.scroll)
            .flex_1()
            .mt(px(theme::SPACE_2))
            .mx(px(-theme::ROW_INSET))
            .pb(px(theme::SIDEBAR_INSET));
            if motion::reduced(cx) {
                rows.into_any_element()
            } else {
                rows.with_animation(
                    rows_key,
                    motion::animation(Transition::duration(0.14)),
                    |rows, p| rows.opacity(p),
                )
                .into_any_element()
            }
        };
        // The app draws this view cached, which lays its root out on its own rather than as a
        // flex child: without a size it shrinks to the header and the rows get no height.
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .child(crate::window::native_layers::begin_hover_scope(
                crate::window::native_layers::HoverScope::TrackList,
            ))
            .child(header)
            .child(body)
            .children(
                (count > 0).then(|| Scrollbar::vertical(&self.scroll).mode(ScrollbarMode::Always)),
            )
    }
}
