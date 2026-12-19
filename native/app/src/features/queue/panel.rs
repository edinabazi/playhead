//! The queue panel: "Now Playing" with the playing item, then "Up Next" as a virtual list. It
//! reads the queue from the session settings and loads the tracks it shows from the store.

use std::collections::HashMap;

use gpui_kit::{
    div, prelude::*, px, uniform_list, AnyElement, App, Context, Entity, EventEmitter, IntoElement,
    MouseButton, ParentElement, Render, Styled, Subscription, Window,
};
use playhead_model::list::DropEdge;
use playhead_model::queue;
use playhead_model::records::LibraryTrack;
use playhead_model::settings::QueueItem;

use super::drag::QueueDrag;
use super::motion;
use crate::features::tracks::{ActiveBarsSlot, DraggedTracks};
use crate::stores::playback::QueuePosition;
use crate::stores::{LibraryEvent, LibraryStore, PlaybackStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::now_playing::{bars_time, BarsTicker};
use crate::widgets::{Icon, IconButton};

#[derive(Clone, Debug)]
pub enum QueueEvent {
    SaveAsPlaylist(Vec<String>),
}

/// The empty queue's drop box, at least.
const EMPTY_HEIGHT: f32 = 180.0;
/// Cap in-memory queue track metadata so a 100k-item queue stays light in RAM.
const MAX_CACHED_TRACKS: usize = 512;

pub struct QueuePanel {
    library: Entity<LibraryStore>,
    pub(super) playback: Entity<PlaybackStore>,
    tracks: HashMap<String, LibraryTrack>,
    /// The row being dragged and where it would land.
    pub(super) dragging: Option<String>,
    pub(super) drop: Option<(String, DropEdge)>,
    /// The row under the pointer, whose remove button shows over its text.
    pub(super) hovered: Option<String>,
    bars: BarsTicker,
    /// Where the now-playing bars are in their motion this frame.
    pub(super) bars_time: Option<f64>,
    /// Shared screen-space bounds of the now-playing row's 20x20 bars slot, painted by a sibling
    /// overlay in `PlayheadApp` so macOS runs them in Core Animation without busting `Sidebar`'s
    /// view cache.
    pub(super) active_bars: ActiveBarsSlot,
    /// What the panel last mounted (content or the empty state), how many times, and when:
    /// each mount plays the entrances again.
    shown: Option<bool>,
    mounts: u64,
    mounted_at: f64,
    _observe: Subscription,
    _playback_observe: Subscription,
    _library_events: Subscription,
}

impl EventEmitter<QueueEvent> for QueuePanel {}

impl QueuePanel {
    pub fn new(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let observe = cx.observe(&library, |this, _, cx| {
            if !this.is_open(cx) {
                this.shown = None;
                this.tracks.clear();
                this.active_bars.clear();
            }
            cx.notify();
        });
        let mut last_playing = {
            let pb = playback.read(cx);
            (pb.status().track_id.clone(), pb.is_playing())
        };
        let playback_observe = cx.observe(&playback, move |this, playback, cx| {
            let pb = playback.read(cx);
            let next = (pb.status().track_id.clone(), pb.is_playing());
            if next != last_playing {
                last_playing = next;
                if this.is_open(cx) {
                    cx.notify();
                } else {
                    this.active_bars.clear();
                }
            }
        });
        let library_events = cx.subscribe(&library, |this, _, event, cx| match event {
            LibraryEvent::TracksChanged => {
                this.tracks.clear();
                cx.notify();
            }
            LibraryEvent::TrackMetadataUpdated(updated) => {
                let mut changed = false;
                for track in updated {
                    if let Some(slot) = this.tracks.get_mut(&track.id) {
                        *slot = track.clone();
                        changed = true;
                    }
                }
                if changed {
                    cx.notify();
                }
            }
            _ => {}
        });
        Self {
            library,
            playback,
            tracks: HashMap::new(),
            dragging: None,
            drop: None,
            hovered: None,
            bars: BarsTicker::default(),
            bars_time: None,
            active_bars: ActiveBarsSlot::default(),
            shown: None,
            mounts: 0,
            mounted_at: 0.0,
            _observe: observe,
            _playback_observe: playback_observe,
            _library_events: library_events,
        }
    }

    pub fn active_bars(&self) -> ActiveBarsSlot {
        self.active_bars.clone()
    }

    /// Fetches only the requested track ids that are missing from the bounded local cache.
    fn ensure_tracks(&mut self, ids: &[String], cx: &mut Context<Self>) {
        let missing: Vec<String> = ids
            .iter()
            .filter(|id| !self.tracks.contains_key(id.as_str()))
            .cloned()
            .collect();
        if missing.is_empty() {
            return;
        }
        if self.tracks.len() + missing.len() > MAX_CACHED_TRACKS {
            // Keep cache bounded when scrolling far into a 100k queue.
            self.tracks.clear();
        }
        match self.library.read(cx).store().tracks_by_ids(&missing) {
            Ok(tracks) => self
                .tracks
                .extend(tracks.into_iter().map(|track| (track.id.clone(), track))),
            Err(error) => log::warn!("could not load queue tracks: {error}"),
        }
        let playback = self.playback.read(cx);
        let integrations = playback.integrations().clone();
        let sc = integrations.read(cx);
        for id in &missing {
            if !self.tracks.contains_key(id.as_str()) {
                if let Some(track) = playback
                    .external_track(id)
                    .or_else(|| sc.soundcloud_track(id))
                {
                    self.tracks.insert(id.clone(), track.clone());
                }
            }
        }
    }

    fn is_open(&self, cx: &App) -> bool {
        self.library
            .read(cx)
            .shell()
            .settings
            .session
            .queue
            .panel_open
    }

    fn save_queue_as_playlist(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = {
            let session = &self.library.read(cx).shell().settings.session;
            let items = queue::visible_items(&session.queue, session.shuffle_enabled);
            let mut seen = std::collections::HashSet::new();
            items
                .iter()
                .filter(|item| !item.track_id.starts_with("sc:"))
                .filter(|item| seen.insert(item.track_id.clone()))
                .map(|item| item.track_id.clone())
                .collect()
        };
        if !ids.is_empty() {
            cx.emit(QueueEvent::SaveAsPlaylist(ids));
        }
    }

    /// A section's name, like the sidebar's group labels.
    fn label(text: &'static str) -> impl IntoElement {
        div()
            .px(px(theme::SPACE_4))
            .pb(px(theme::SPACE_2))
            .text_style(TextStyle::Caption)
            .text_color(theme::muted())
            .child(text)
    }

    /// A dashed hairline box with a muted line in it: where tracks would go.
    fn dashed(text: &'static str) -> gpui_kit::Div {
        div()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme::RADIUS_MD))
            .border_1()
            .border_dashed()
            .border_color(theme::hairline())
            .px(px(theme::SPACE_6))
            .text_style(TextStyle::Footnote)
            .text_color(theme::muted())
            .child(text)
    }

    /// Renders only the visible slice of upcoming queue items without cloning the full queue.
    fn upcoming(
        &self,
        upcoming_start: usize,
        upcoming_len: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (mounts, delay) = (self.mounts, self.delay(motion::UP_NEXT_DELAY));
        if upcoming_len == 0 {
            let empty = Self::dashed("Nothing up next").py(px(theme::SPACE_7));
            return motion::item_rise(empty, "queue-no-upcoming", mounts, delay, cx);
        }
        uniform_list(
            "queue-upcoming",
            upcoming_len,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let slice_items: Vec<QueueItem> = {
                    let session = &this.library.read(cx).shell().settings.session;
                    let visible = queue::visible_items(&session.queue, session.shuffle_enabled);
                    let start = upcoming_start + range.start;
                    let end = (upcoming_start + range.end).min(visible.len());
                    if start < end {
                        visible[start..end].to_vec()
                    } else {
                        Vec::new()
                    }
                };
                let ids: Vec<String> = slice_items
                    .iter()
                    .map(|item| item.track_id.clone())
                    .collect();
                this.ensure_tracks(&ids, cx);
                slice_items
                    .iter()
                    .filter_map(|item| {
                        let track = this.tracks.get(&item.track_id)?.clone();
                        let row = div().child(this.row(item, &track, false, cx));
                        let name = format!("queue-row-{}", item.id);
                        let delay = this.delay(motion::UP_NEXT_DELAY);
                        Some(motion::item_rise(row, &name, this.mounts, delay, cx))
                    })
                    .collect()
            }),
        )
        .flex_1()
        .min_h_0()
        .into_any_element()
    }
}

impl QueuePanel {
    /// What is left of a section's delay since the panel mounted.
    fn delay(&self, delay: f64) -> f64 {
        delay - (crate::widgets::motion::now() - self.mounted_at)
    }

    fn mount(&mut self, content: bool) {
        if self.shown != Some(content) {
            self.shown = Some(content);
            self.mounts += 1;
            self.mounted_at = crate::widgets::motion::now();
        }
    }
}

impl Render for QueuePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.active_bars.clear();
        // On macOS the sibling overlay composites the queue's bars in Core Animation (0% CPU);
        // keep the 10 Hz GPUI ticker only on platforms without native layers.
        let bars_running = !crate::window::native_layers::SUPPORTED
            && self.is_open(cx)
            && self.playback.read(cx).is_playing();
        self.bars.keep(bars_running, window, cx, |panel, cx| {
            panel.is_open(cx) && panel.playback.read(cx).is_playing()
        });
        self.bars_time = bars_time(window, cx);
        if !cx.has_active_drag() && (self.dragging.is_some() || self.drop.is_some()) {
            self.dragging = None;
            self.drop = None;
        }
        // Compute current item and upcoming slice bounds in O(1) without cloning 100k items.
        let (current_item, upcoming_start, upcoming_len, last) = {
            let session = &self.library.read(cx).shell().settings.session;
            let items = queue::visible_items(&session.queue, session.shuffle_enabled);
            let last = items.last().map(|item| item.id.clone());
            match queue::now_and_next(items, session.queue.active_item_id.as_deref()) {
                None => (None, 0, 0, last),
                Some((current, next)) => {
                    let start = items.len().saturating_sub(next.len());
                    (Some(current.clone()), start, next.len(), last)
                }
            }
        };
        if let Some(current) = &current_item {
            self.ensure_tracks(std::slice::from_ref(&current.track_id), cx);
        }
        let current_with_track = current_item
            .and_then(|item| self.tracks.get(&item.track_id).cloned().map(|t| (item, t)));
        self.mount(current_with_track.is_some());
        let mounts = self.mounts;
        let body = match current_with_track {
            None => motion::empty(
                Self::dashed("Drop tracks here to queue them")
                    .h_full()
                    .min_h(px(EMPTY_HEIGHT)),
                mounts,
                cx,
            ),
            Some((current, track)) => {
                let now = motion::item_rise(
                    div().child(self.row(&current, &track, true, cx)),
                    &format!("queue-row-{}", current.id),
                    mounts,
                    self.delay(motion::NOW_PLAYING_DELAY),
                    cx,
                );
                let upcoming = self.upcoming(upcoming_start, upcoming_len, cx);
                let content = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap(px(theme::SPACE_6))
                    .pb(px(theme::SPACE_6))
                    .child(motion::section_rise(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .pr(px(theme::SPACE_2))
                                    .child(Self::label("Now playing"))
                                    .child(
                                        IconButton::new("save-queue-playlist", Icon::ListPlus)
                                            .size(22.0)
                                            .icon_size(13.0)
                                            .tooltip("Save queue as playlist")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.save_queue_as_playlist(cx)
                                            })),
                                    ),
                            )
                            .child(now),
                        "queue-now-playing",
                        mounts,
                        motion::NOW_PLAYING_DELAY,
                        cx,
                    ))
                    .child(motion::section_rise(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .child(Self::label("Up next"))
                            .child(upcoming),
                        "queue-up-next",
                        mounts,
                        motion::UP_NEXT_DELAY,
                        cx,
                    ));
                motion::content_fade(content, mounts, cx)
            }
        };
        // `no-drag`: the sidebar around it moves the window, rows here drag instead.
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .mt(px(theme::SPACE_6))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // Drops below the rows go to the end (`appendDroppedItems`).
            .on_drop(cx.listener(|this, dragged: &DraggedTracks, _, cx| {
                this.drop = None;
                this.playback.update(cx, |playback, cx| {
                    playback.add_to_queue(&dragged.ids, QueuePosition::Later, cx)
                });
            }))
            .on_drop(cx.listener(move |this, drag: &QueueDrag, _, cx| {
                this.drop = None;
                this.dragging = None;
                let Some(last) = last.clone() else { return };
                let moving = vec![drag.item_id.clone()];
                this.playback.update(cx, |playback, cx| {
                    playback.reorder_queue(&moving, &last, DropEdge::After, cx)
                });
            }))
            .child(body)
    }
}
