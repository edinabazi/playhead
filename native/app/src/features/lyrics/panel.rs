//! The Lyrics panel (`LyricsPanel.tsx`), shown in place of the track list: a header with the
//! source and options, any problem with a Retry, then the lines or an empty state. Dropping one
//! `.lrc` file on it uses that file.

use std::time::Duration;

use gpui_kit::{
    div, point, prelude::*, px, AnimationExt, AnyElement, Context, ElementId, Entity,
    ExternalPaths, FontWeight, IntoElement, Render, ScrollHandle, Styled, Subscription, Task,
    Window,
};

use playhead_model::lyrics::{self, Lyrics};
use playhead_model::motion::Transition;

use super::header::header;
use super::lines::lines;
use crate::stores::{LyricsStore, PlaybackStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::button::ButtonSize;
use crate::widgets::icon::{icon, Icon};
use crate::widgets::{motion, Button, ButtonVariant};

const EMPTY_ICON: f32 = 32.0;
const EMPTY_TEXT_WIDTH: f32 = 320.0;
/// The outline a dropped .lrc file lights. It sits outside the column, so the header and lines
/// keep the track list's edges.
const DROP_BORDER: f32 = 2.0;

pub struct LyricsPanel {
    pub(super) lyrics: Entity<LyricsStore>,
    pub(super) playback: Entity<PlaybackStore>,
    pub(super) scroll: ScrollHandle,
    /// The lines keep the playing one in view until the user scrolls them.
    pub(super) following: bool,
    pub(super) active: Option<usize>,
    /// Scroll to the active line after the next layout.
    scroll_pending: bool,
    /// Lightweight timer that wakes right at the next synced lyric line while open and playing.
    sync_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl LyricsPanel {
    pub fn new(
        lyrics: Entity<LyricsStore>,
        playback: Entity<PlaybackStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![
            cx.observe(&lyrics, |this, _, cx| {
                this.scroll_pending = true;
                this.update_active(cx);
                this.sync_timer(cx);
                cx.notify();
            }),
            cx.observe(&playback, |this, _, cx| {
                this.update_active(cx);
                this.sync_timer(cx);
            }),
        ];
        Self {
            lyrics,
            playback,
            scroll: ScrollHandle::new(),
            following: true,
            active: None,
            scroll_pending: true,
            sync_task: None,
            _subscriptions: subscriptions,
        }
    }

    fn synced_lyrics<'a>(&self, cx: &'a Context<Self>) -> Option<&'a Lyrics> {
        let result = self.lyrics.read(cx).result()?;
        result.lyrics.as_ref().filter(|lyrics| lyrics.synced)
    }

    /// Schedules a wakeup for the next synced lyric timestamp while the panel is open and playing.
    fn sync_timer(&mut self, cx: &mut Context<Self>) {
        let should_run = self.lyrics.read(cx).is_open()
            && self.synced_lyrics(cx).is_some()
            && self.playback.read(cx).is_playing();
        if !should_run {
            self.sync_task = None;
            return;
        }
        if self.sync_task.is_some() {
            return;
        }
        self.sync_task = Some(cx.spawn(async move |this, cx| loop {
            let delay = this
                .update(cx, |this, cx| {
                    if !this.lyrics.read(cx).is_open() || !this.playback.read(cx).is_playing() {
                        return None;
                    }
                    this.update_active(cx);
                    let (pos, rate) = this.playback.read(cx).live_playback();
                    let rate = rate.max(0.25);
                    let next_time = this.synced_lyrics(cx).and_then(|lyrics| {
                        let start = this.active.map_or(0, |i| i + 1);
                        lyrics.lines.get(start..)?.iter().find_map(|line| line.time)
                    });
                    let secs = match next_time {
                        Some(t) if t > pos => ((t - pos) / rate + 0.015).clamp(0.05, 0.5),
                        _ => 0.25,
                    };
                    Some(Duration::from_secs_f64(secs))
                })
                .ok()
                .flatten();
            let Some(delay) = delay else {
                let _ = this.update(cx, |this, _| this.sync_task = None);
                break;
            };
            cx.background_executor().timer(delay).await;
        }));
    }

    /// Re-renders only when the playing line changes, as `LyricLines` does.
    fn update_active(&mut self, cx: &mut Context<Self>) {
        if !self.lyrics.read(cx).is_open() {
            return;
        }
        let time = self.playback.read(cx).live_position();
        let active = self
            .synced_lyrics(cx)
            .and_then(|lyrics| lyrics::active_index(&lyrics.lines, time));
        if active != self.active {
            self.active = active;
            self.scroll_pending = true;
            cx.notify();
        }
    }

    pub(super) fn follow(&mut self, cx: &mut Context<Self>) {
        self.following = true;
        self.scroll_pending = true;
        cx.notify();
    }

    /// Keyboard navigation (`↑`/`↓`): steps between synced lines (seeking playback) or scrolls
    /// unsynced lyrics cleanly.
    pub fn step_line(&mut self, delta: isize, cx: &mut Context<Self>) {
        if let Some(lyrics) = self.synced_lyrics(cx).cloned() {
            if lyrics.lines.is_empty() {
                return;
            }
            let current = self.active.unwrap_or(0) as isize;
            let next = (current + delta).clamp(0, lyrics.lines.len().saturating_sub(1) as isize)
                as usize;
            if let Some(time) = lyrics.lines[next].time {
                self.playback.update(cx, |p, cx| p.seek_to(time, cx));
            }
            self.active = Some(next);
            self.following = true;
            self.scroll_pending = true;
            cx.notify();
            return;
        }
        self.following = false;
        let offset = self.scroll.offset();
        let max = self.scroll.max_offset();
        let next_y = (offset.y - px(delta as f32 * 48.0)).clamp(-max.y, px(0.0));
        self.scroll.set_offset(point(offset.x, next_y));
        cx.notify();
    }

    /// Puts the playing line a little above the middle, where Electron scrolls it.
    fn scroll_to_active(&mut self) {
        if !self.following {
            return;
        }
        let Some(index) = self.active else {
            self.scroll.set_offset(point(px(0.0), px(0.0)));
            return;
        };
        let (Some(item), view) = (self.scroll.bounds_for_item(index), self.scroll.bounds()) else {
            return;
        };
        let offset = self.scroll.offset();
        let target = view.top() + view.size.height * 0.38;
        let delta = item.center().y - target;
        let max = self.scroll.max_offset();
        let y = (offset.y - delta).clamp(-max.y, px(0.0));
        self.scroll.set_offset(point(offset.x, y));
    }

    fn empty_state(&self, cx: &mut Context<Self>) -> AnyElement {
        let store = self.lyrics.read(cx);
        let (loading, local) = (store.loading(), store.local());
        let title = if loading {
            "Loading lyrics…"
        } else if store.track().is_none() {
            "Play a track to see its lyrics"
        } else if !local {
            "Lyrics are available for local tracks"
        } else if store.message().is_some() {
            "Lyrics unavailable"
        } else {
            "No lyrics found"
        };
        let choosing = store.choosing();
        let lyrics = self.lyrics.clone();
        div()
            .id("lyrics-empty")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .px(px(theme::SPACE_9))
            .py(px(theme::SPACE_7))
            .child(div().mb(px(theme::SPACE_6)).child(icon(
                Icon::Captions,
                EMPTY_ICON,
                theme::faint(),
            )))
            .child(
                div()
                    .text_style(TextStyle::Callout)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::ink())
                    .child(title),
            )
            .when(!loading && local, |column| {
                column
                    .child(
                        div()
                            .mt(px(theme::SPACE_3))
                            .max_w(px(EMPTY_TEXT_WIDTH))
                            .text_center()
                            .text_style(TextStyle::Footnote)
                            .text_color(theme::muted())
                            .child(
                                "Choose a lyrics file, or place a matching .lrc file beside \
                                 this track.",
                            ),
                    )
                    .child(
                        div().mt(px(theme::SPACE_7)).child(
                            Button::new("lyrics-choose", "Choose lyrics file…")
                                .variant(ButtonVariant::Secondary)
                                .leading(Icon::FolderOpen)
                                .disabled(choosing)
                                .on_click(move |_, _, cx| {
                                    lyrics.update(cx, |lyrics, cx| lyrics.choose_file(cx))
                                }),
                        ),
                    )
                    .child(
                        div()
                            .mt(px(theme::SPACE_5))
                            .text_style(TextStyle::Caption)
                            .text_color(theme::muted())
                            .child("You can also drop an .lrc file here"),
                    )
            })
            .into_any_element()
    }

    fn message(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let text = self.lyrics.read(cx).message()?.to_string();
        let lyrics = self.lyrics.clone();
        Some(
            div()
                .mt(px(theme::SPACE_3))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(theme::SPACE_5))
                .rounded(px(theme::RADIUS_SM))
                .bg(theme::hover_tint())
                .px(px(theme::SPACE_5))
                .py(px(theme::SPACE_3))
                .text_style(TextStyle::Footnote)
                .text_color(theme::muted())
                .child(div().flex_1().child(text))
                .child(
                    Button::new("lyrics-retry", "Retry")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Small)
                        .on_click(move |_, _, cx| {
                            lyrics.update(cx, |lyrics, cx| {
                                lyrics.dismiss_error(cx);
                                lyrics.refresh(cx);
                            })
                        }),
                )
                .into_any_element(),
        )
    }
}

impl Render for LyricsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.scroll_pending) {
            let entity = cx.entity();
            window.on_next_frame(move |_, cx| {
                entity.update(cx, |this, _| this.scroll_to_active());
            });
        }
        let lyrics = self
            .lyrics
            .read(cx)
            .result()
            .and_then(|result| result.lyrics.clone());
        let drop_target = self.lyrics.clone();
        // `LyricsPanel.tsx` fades in over 0.18 s, again for every track (it is keyed by track).
        let track = self.playback.read(cx).status().track_id.clone();
        let panel = div()
            .id("lyrics-panel")
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .rounded(px(theme::RADIUS_MD))
            .m(px(-DROP_BORDER))
            .border(px(DROP_BORDER))
            .border_color(theme::alpha(theme::line_strong(), 0.0))
            .drag_over::<ExternalPaths>(|style, _, _, _| style.border_color(theme::line_strong()))
            .on_drop(move |paths: &ExternalPaths, _, cx| {
                cx.stop_propagation();
                let paths = paths.paths().to_vec();
                drop_target.update(cx, |lyrics, cx| lyrics.drop_files(&paths, cx));
            })
            .child(header(self, cx))
            .children(self.message(cx))
            .child(match lyrics {
                Some(lyrics) => lines(self, lyrics, cx),
                None => self.empty_state(cx),
            });
        if motion::reduced(cx) {
            panel.into_any_element()
        } else {
            panel
                .with_animation(
                    ElementId::Name(format!("lyrics-fade-{}", track.unwrap_or_default()).into()),
                    motion::animation(Transition::duration(0.18)),
                    |panel, p| panel.opacity(p),
                )
                .into_any_element()
        }
    }
}
