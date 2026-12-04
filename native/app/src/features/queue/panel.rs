//! The queue panel: "Now Playing" with the playing item, then "Up Next" as a virtual list. It
//! reads the queue from the session settings and loads the tracks it shows from the store.

use std::collections::HashMap;

use gpui_kit::{
    div, prelude::*, px, uniform_list, AnyElement, App, Context, Entity, IntoElement, MouseButton,
    ParentElement, Render, Styled, Subscription, Window,
};
use playhead_model::list::DropEdge;
use playhead_model::queue;
use playhead_model::records::LibraryTrack;
use playhead_model::settings::QueueItem;

use super::drag::QueueDrag;
use super::motion;
use crate::features::tracks::DraggedTracks;
use crate::stores::playback::QueuePosition;
use crate::stores::{LibraryStore, PlaybackStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::now_playing::{bars_time, BarsTicker};

/// The empty queue's drop box, at least.
const EMPTY_HEIGHT: f32 = 180.0;

pub struct QueuePanel {
    library: Entity<LibraryStore>,
    pub(super) playback: Entity<PlaybackStore>,
    tracks: HashMap<String, LibraryTrack>,
    /// The row being dragged and where it would land.
    pub(super) dragging: Option<String>,
    pub(super) drop: Option<(String, DropEdge)>,
    bars: BarsTicker,
    /// Where the now-playing bars are in their motion this frame.
    pub(super) bars_time: Option<f64>,
    /// What the panel last mounted (content or the empty state), how many times, and when:
    /// each mount plays the entrances again.
    shown: Option<bool>,
    mounts: u64,
    mounted_at: f64,
    _observe: Subscription,
}

impl QueuePanel {
    pub fn new(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let observe = cx.observe(&library, |this, _, cx| {
            if !this.is_open(cx) {
                this.shown = None;
            }
            this.load_tracks(cx);
            cx.notify();
        });
        let mut panel = Self {
            library,
            playback,
            tracks: HashMap::new(),
            dragging: None,
            drop: None,
            bars: BarsTicker::default(),
            bars_time: None,
            shown: None,
            mounts: 0,
            mounted_at: 0.0,
            _observe: observe,
        };
        panel.load_tracks(cx);
        panel
    }

    fn items(&self, cx: &Context<Self>) -> (Vec<QueueItem>, Option<String>) {
        let session = &self.library.read(cx).shell().settings.session;
        let items = queue::visible_items(&session.queue, session.shuffle_enabled).to_vec();
        (items, session.queue.active_item_id.clone())
    }

    /// Fetches the tracks of queue items it has not seen yet.
    fn load_tracks(&mut self, cx: &mut Context<Self>) {
        if !self
            .library
            .read(cx)
            .shell()
            .settings
            .session
            .queue
            .panel_open
        {
            return;
        }
        let (items, _) = self.items(cx);
        let missing: Vec<String> = items
            .iter()
            .filter(|item| !self.tracks.contains_key(&item.track_id))
            .map(|item| item.track_id.clone())
            .collect();
        if missing.is_empty() {
            return;
        }
        match self.library.read(cx).store().tracks_by_ids(&missing) {
            Ok(tracks) => self
                .tracks
                .extend(tracks.into_iter().map(|track| (track.id.clone(), track))),
            Err(error) => log::warn!("could not load queue tracks: {error}"),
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

    fn upcoming(&self, upcoming: Vec<QueueItem>, cx: &mut Context<Self>) -> AnyElement {
        let (mounts, delay) = (self.mounts, self.delay(motion::UP_NEXT_DELAY));
        if upcoming.is_empty() {
            let empty = Self::dashed("Nothing up next").py(px(theme::SPACE_7));
            return motion::item_rise(empty, "queue-no-upcoming", mounts, delay, cx);
        }
        uniform_list(
            "queue-upcoming",
            upcoming.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|index| {
                        let item = upcoming.get(index)?;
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
        // The panel only draws while open; the bars stop with it.
        self.bars
            .keep(true, window, cx, |panel, cx| panel.is_open(cx));
        self.bars_time = bars_time(window);
        if !cx.has_active_drag() && (self.dragging.is_some() || self.drop.is_some()) {
            self.dragging = None;
            self.drop = None;
        }
        let (items, active) = self.items(cx);
        let valid: Vec<QueueItem> = items
            .into_iter()
            .filter(|item| self.tracks.contains_key(&item.track_id))
            .collect();
        let last = valid.last().map(|item| item.id.clone());
        let parts = queue::now_and_next(&valid, active.as_deref());
        self.mount(parts.is_some());
        let mounts = self.mounts;
        let body = match parts {
            None => motion::empty(
                Self::dashed("Drop tracks here to queue them")
                    .h_full()
                    .min_h(px(EMPTY_HEIGHT)),
                mounts,
                cx,
            ),
            Some((current, next)) => {
                let track = self.tracks[&current.track_id].clone();
                let now = motion::item_rise(
                    div().child(self.row(current, &track, true, cx)),
                    &format!("queue-row-{}", current.id),
                    mounts,
                    self.delay(motion::NOW_PLAYING_DELAY),
                    cx,
                );
                let upcoming = self.upcoming(next.to_vec(), cx);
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
                            .child(Self::label("Now playing"))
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
                motion::content_fade(content, mounts)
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
