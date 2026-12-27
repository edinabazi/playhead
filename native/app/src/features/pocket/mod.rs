//! The pocket player: Playhead at its smallest, for the menu bar panel and the mini player. The
//! cover, title and heart; a short waveform to seek; the transport; volume. The panel adds the
//! next few tracks and a way back to the app.

mod scrubber;
mod up_next;
mod volume;

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{
    div, prelude::*, px, AnyElement, Context, Entity, EventEmitter, IntoElement, ParentElement,
    Render, Styled, Subscription, Task, Window,
};
use playhead_model::actions::toggle_favorite;
use playhead_model::playback_loop::PlaybackLoop;
use playhead_model::records::LibraryTrack;
use playhead_model::settings::RepeatMode;
use playhead_model::{format, queue};

use crate::features::player::markers::MarkerLayer;
use crate::features::player::play_button;
use crate::features::player::waveform::{ScrubPreview, ScrubThrottle};
use crate::stores::{LibraryStore, PlaybackStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::artwork::Artwork;
use crate::widgets::heart::FavoriteHeart;
use crate::widgets::{Icon, IconButton};
use crate::window::{self as frame, no_drag};
use scrubber::Scrubber;
use up_next::UpNextRow;
use volume::VolumeLine;

const ART: f32 = 60.0;
const UP_NEXT: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum Layout {
    /// Under the menu bar icon: adds Up Next and the footer.
    Panel,
    /// The mini player window.
    Mini,
}

#[derive(Clone, Copy, Debug)]
pub enum PocketEvent {
    OpenApp,
    MiniPlayer,
}

/// Visual fields of `PlaybackStore` that actually change what `PocketPlayer` draws.
/// The native sweep and GPUI fallback each read the live clock independently.
/// Store changes matter for the labels, play state, and seeks while stopped.
#[derive(Clone, Debug, Default, PartialEq)]
struct PocketSnapshot {
    track_id: Option<String>,
    playing: bool,
    loading: bool,
    buffering: bool,
    failed: bool,
    has_waveform: bool,
    duration: f64,
    section: Option<PlaybackLoop>,
    volume_pct: i32,
    muted: bool,
    shown_second: i64,
    stopped_position: Option<f64>,
}

impl PocketSnapshot {
    fn of(pb: &PlaybackStore) -> Self {
        let status = pb.status();
        let track = pb.track();
        let duration = if status.duration > 0.0 {
            status.duration
        } else {
            track.map_or(0.0, |t| t.duration)
        };
        let position = status.position.clamp(0.0, duration.max(0.0));
        Self {
            track_id: track.map(|t| t.id.clone()),
            playing: pb.is_playing(),
            section: pb.section(),
            loading: status.loading,
            buffering: status.buffering,
            failed: pb.error().is_some(),
            has_waveform: pb.waveform().is_some_and(|waveform| !waveform.is_empty()),
            duration,
            volume_pct: (pb.volume() * 100.0).round() as i32,
            muted: pb.is_muted(),
            shown_second: position.floor() as i64,
            stopped_position: (!pb.is_playing()).then_some(position),
        }
    }
}

/// A render can precede the first audio callback. Retry without repainting
/// until the heard clock moves, then let the next paint arm a new task.
/// A native sweep only needs this while waiting for its initial rate.
fn cursor_delays(fallback: bool, duration: f64, rate: f64) -> Option<[u64; 5]> {
    if !fallback && rate > 0.0 {
        return None;
    }
    let first = if rate <= 0.0 {
        16
    } else if duration < 60.0 * rate {
        33
    } else {
        66
    };
    Some([first, 32, 64, 128, 256])
}

fn cursor_changed((position, rate): (f64, f64), (next, advancing): (f64, f64)) -> bool {
    next != position || (rate <= 0.0 && advancing > 0.0)
}

pub struct PocketPlayer {
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    layout: Layout,
    /// False while the main window is in full mode (so the hidden mini-player entity never wakes
    /// GPUI on playback ticks).
    visible: bool,
    /// The queue items after the playing one, with their tracks, and the item ids they were
    /// loaded for.
    up_next: Vec<(String, LibraryTrack)>,
    up_next_for: Vec<String>,
    markers: Option<Entity<MarkerLayer>>,
    scrub: Entity<Option<ScrubPreview>>,
    scrub_throttle: ScrubThrottle,
    fallback: Rc<Cell<bool>>,
    tick: Option<Task<()>>,
    visibility: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PocketEvent> for PocketPlayer {}

impl PocketPlayer {
    pub fn new(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        layout: Layout,
        cx: &mut Context<Self>,
    ) -> Self {
        let scrub = cx.new(|_| None);
        let mut last_snapshot = PocketSnapshot::of(playback.read(cx));
        let visible = layout == Layout::Panel;
        let subscriptions = vec![
            cx.observe(&playback, move |this, playback, cx| {
                if !this.visible {
                    return;
                }
                let next = PocketSnapshot::of(playback.read(cx));
                if next != last_snapshot {
                    last_snapshot = next;
                    cx.notify();
                }
            }),
            cx.observe(&library, |this, _, cx| {
                if this.visible {
                    cx.notify();
                }
            }),
            cx.observe(&scrub, |this, _, cx| {
                if this.visible {
                    cx.notify();
                }
            }),
        ];
        let markers = (layout == Layout::Mini)
            .then(|| cx.new(|_| MarkerLayer::new(library.clone(), playback.clone())));
        Self {
            markers,
            library,
            playback,
            layout,
            visible,
            up_next: Vec::new(),
            up_next_for: Vec::new(),
            scrub,
            scrub_throttle: ScrubThrottle::new(Instant::now()),
            fallback: Rc::new(Cell::new(!frame::native_layers::SUPPORTED)),
            tick: None,
            visibility: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible != visible {
            self.visible = visible;
            if !visible {
                self.tick = None;
            }
            if visible {
                cx.notify();
            }
        }
    }

    /// The store only publishes elapsed seconds. On GPUI, sample the audio clock
    /// between them. Arm at most one tick per paint so a hidden view cannot spin.
    fn schedule_cursor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.visibility.is_none() {
            let weak = cx.weak_entity();
            self.visibility = Some(window.observe_window_visibility(move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    if !window.is_visible() {
                        this.tick = None;
                    } else if this.visible {
                        cx.notify();
                    }
                });
            }));
        }
        if !self.wants_tick(cx) || !window.is_visible() {
            self.tick = None;
            return;
        }
        if self.tick.is_some() {
            return;
        }
        let pb = self.playback.read(cx);
        let clock = pb.waveform_playback();
        let Some(delays) = cursor_delays(self.fallback.get(), pb.status().duration, clock.1) else {
            return;
        };
        self.tick = Some(cx.spawn(async move |this, cx| {
            for (index, delay) in delays.into_iter().enumerate() {
                cx.background_executor()
                    .timer(Duration::from_millis(delay))
                    .await;
                let retry = this.update(cx, |this, cx| {
                    if this.wants_tick(cx) {
                        if cursor_changed(clock, this.playback.read(cx).waveform_playback()) {
                            cx.notify();
                        } else if index + 1 < delays.len() {
                            return true;
                        }
                    }
                    this.tick = None;
                    false
                });
                if !matches!(retry, Ok(true)) {
                    break;
                }
            }
        }));
    }

    fn wants_tick(&self, cx: &Context<Self>) -> bool {
        if !self.visible {
            return false;
        }
        let pb = self.playback.read(cx);
        pb.is_playing()
            && !pb.status().loading
            && !pb.status().buffering
            && pb.error().is_none()
            && !self.scrub.read(cx).as_ref().is_some_and(|preview| {
                preview.track_id.as_deref() == pb.track().map(|track| track.id.as_str())
            })
            && pb.waveform().is_some_and(|waveform| !waveform.is_empty())
    }

    fn refresh_up_next(&mut self, cx: &mut Context<Self>) {
        let items: Vec<(String, String)> = {
            let session = &self.library.read(cx).shell().settings.session;
            let visible = queue::visible_items(&session.queue, session.shuffle_enabled);
            let start = queue::active_index(&session.queue, session.shuffle_enabled)
                .map_or(0, |index| index + 1);
            visible
                .iter()
                .skip(start)
                .take(UP_NEXT)
                .map(|item| (item.id.clone(), item.track_id.clone()))
                .collect()
        };
        let item_ids: Vec<String> = items.iter().map(|(item, _)| item.clone()).collect();
        if item_ids == self.up_next_for {
            return;
        }
        let track_ids: Vec<String> = items.iter().map(|(_, track)| track.clone()).collect();
        let mut found = self
            .library
            .read(cx)
            .store()
            .tracks_by_ids(&track_ids)
            .unwrap_or_default();
        let playback = self.playback.read(cx);
        let integrations = playback.integrations().clone();
        self.up_next = items
            .into_iter()
            .filter_map(|(item, track_id)| {
                let track = match found.iter().position(|track| track.id == track_id) {
                    Some(index) => found.swap_remove(index),
                    None => playback
                        .external_track(&track_id)
                        .or_else(|| integrations.read(cx).soundcloud_track(&track_id))?
                        .clone(),
                };
                Some((item, track))
            })
            .collect();
        self.up_next_for = item_ids;
    }

    fn header(&self, track: Option<&LibraryTrack>, cx: &mut Context<Self>) -> impl IntoElement {
        let integrations = self.playback.read(cx).integrations().clone();
        let sc_sync = self
            .library
            .read(cx)
            .shell()
            .settings
            .soundcloud
            .like_sync_enabled
            && integrations.read(cx).soundcloud().connected;
        let loved = track.is_some_and(|track| {
            self.library.read(cx).is_favorite(&track.id)
                || (sc_sync
                    && track.is_soundcloud()
                    && integrations.read(cx).is_soundcloud_liked(&track.id))
        });
        let (title, subtitle) = match track {
            Some(track) => {
                let artist = track.display_artist().to_string();
                let subtitle = match track.album.as_deref().filter(|album| !album.is_empty()) {
                    Some(album) if !artist.is_empty() => format!("{artist} — {album}"),
                    Some(album) => album.to_string(),
                    None => artist,
                };
                (track.display_title().to_string(), subtitle)
            }
            None => (
                "Not Playing".to_string(),
                "Pick something to play in Playhead".to_string(),
            ),
        };
        let cover = match track {
            Some(track) => Artwork::sized(track, ART, theme::RADIUS_SM, 24.0),
            None => Artwork::empty(ART, theme::RADIUS_SM, 24.0),
        };
        let (library, id, sc_track) = (
            self.library.clone(),
            track.map(|track| track.id.clone()),
            track.cloned(),
        );
        div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_5))
            .child(cover)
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
                            .text_style(TextStyle::Callout)
                            .text_color(if track.is_some() {
                                theme::ink()
                            } else {
                                theme::muted()
                            })
                            .child(title),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_style(TextStyle::Footnote)
                            .text_color(theme::muted())
                            .child(subtitle),
                    ),
            )
            .child(
                no_drag(div()).child(
                    FavoriteHeart::new("pocket-heart", loved)
                        .disabled(
                            id.as_deref()
                                .is_none_or(crate::stores::playback::is_external_track_id),
                        )
                        .on_click(move |_, _, cx| {
                            if let Some(id) = id.clone() {
                                let sync_sc = sc_track.as_ref().is_some_and(|t| t.is_soundcloud())
                                    && integrations.read(cx).soundcloud().connected
                                    && library
                                        .read(cx)
                                        .shell()
                                        .settings
                                        .soundcloud
                                        .like_sync_enabled;
                                if let Some(track) = sc_track.clone().filter(|_| sync_sc) {
                                    let was_liked = library.read(cx).is_favorite(&id)
                                        || integrations.read(cx).is_soundcloud_liked(&id);
                                    let next_liked = !was_liked;
                                    integrations.update(cx, |int, cx| {
                                        int.sync_soundcloud_like(track, next_liked, cx);
                                    });
                                    if !next_liked && library.read(cx).is_favorite(&id) {
                                        library.update(cx, |library, cx| {
                                            library.update(cx, |shell| toggle_favorite(shell, &id))
                                        });
                                    }
                                } else {
                                    library.update(cx, |library, cx| {
                                        library.update(cx, |shell| toggle_favorite(shell, &id))
                                    });
                                }
                            }
                        }),
                ),
            )
    }

    fn progress(
        &self,
        track: Option<&LibraryTrack>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let native_host = frame::native_layers::host(window, cx);
        let playback = self.playback.read(cx);
        let status = playback.status();
        let (live_position, advancing) = playback.waveform_playback();
        let playing = playback.is_playing()
            && !status.loading
            && !status.buffering
            && playback.error().is_none();
        let duration = if status.duration > 0.0 {
            status.duration
        } else {
            track.map_or(0.0, |track| track.duration)
        };
        let track_id = track.map(|track| track.id.clone());
        let scrub_fraction = self
            .scrub
            .read(cx)
            .as_ref()
            .filter(|preview| preview.track_id == track_id)
            .map(|preview| preview.fraction);
        let position = scrub_fraction
            .map_or(live_position, |at| at * duration)
            .clamp(0.0, duration.max(0.0));
        let progress = if let Some(at) = scrub_fraction {
            at.clamp(0.0, 1.0) as f32
        } else if duration > 0.0 {
            (position / duration) as f32
        } else {
            0.0
        };
        let time = |text: String| {
            div()
                .text_style(TextStyle::Caption)
                .font_family(theme::mono_family())
                .text_color(theme::faint())
                .child(text)
        };
        let (elapsed, remaining) = match track {
            Some(_) => (
                format::duration(position),
                format!("-{}", format::duration(duration - position)),
            ),
            None => ("0:00".to_string(), "0:00".to_string()),
        };
        no_drag(div())
            .flex()
            .flex_col()
            .gap(px(theme::SPACE_2))
            .child(Scrubber {
                fallback: self.fallback.clone(),
                ink: theme::palette::waveform_ink(
                    self.library
                        .read(cx)
                        .shell()
                        .settings
                        .appearance
                        .waveform_color,
                ),
                waveform: playback.waveform().cloned(),
                markers: self.markers.clone(),
                section: playback
                    .section()
                    .filter(|_| self.layout == Layout::Mini && duration > 0.0),
                marker_range: self
                    .markers
                    .as_ref()
                    .map(|_| playback.active_marker_range(cx))
                    .filter(|range| range.is_active()),
                progress,
                position,
                duration,
                advancing,
                playing,
                scrubbing: scrub_fraction.is_some(),
                height: if self.layout == Layout::Mini {
                    34.0
                } else {
                    30.0
                },
                enabled: track.is_some() && duration > 0.0,
                track_id,
                scrub: self.scrub.clone(),
                scrub_throttle: self.scrub_throttle.clone(),
                native_host,
                playback: self.playback.clone(),
            })
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(time(elapsed))
                    .child(time(remaining)),
            )
    }

    fn transport(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let playback = self.playback.read(cx);
        let session = &self.library.read(cx).shell().settings.session;
        let (shuffle, repeat) = (session.shuffle_enabled, session.repeat_mode);
        let enabled = playback.track().is_some() && !playback.status().loading;
        let playing = playback.is_playing();
        let act = |f: fn(&mut PlaybackStore, &mut Context<PlaybackStore>)| {
            let playback = self.playback.clone();
            move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut gpui_kit::App| {
                playback.update(cx, f)
            }
        };
        let mode = |id: &'static str, icon: Icon, active: bool, tip: &'static str| {
            IconButton::new(id, icon)
                .size(32.0)
                .icon_size(17.0)
                .active(active)
                .tooltip(tip)
        };
        let skip = |id: &'static str, icon: Icon, tip: &'static str| {
            IconButton::new(id, icon)
                .size(36.0)
                .icon_size(18.0)
                .disabled(!enabled)
                .tooltip(tip)
        };
        let (repeat_icon, repeat_tip) = match repeat {
            RepeatMode::One => (Icon::Repeat1, "Repeat one"),
            RepeatMode::All => (Icon::Repeat, "Repeat all"),
            RepeatMode::Off => (Icon::Repeat, "Repeat"),
        };
        no_drag(div())
            .flex()
            .items_center()
            .justify_between()
            .child(
                mode("pocket-shuffle", Icon::Shuffle, shuffle, "Shuffle")
                    .on_click(act(|playback, cx| playback.toggle_shuffle(cx))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::SPACE_5))
                    .child(
                        skip("pocket-previous", Icon::SkipBackFilled, "Previous")
                            .on_click(act(|playback, cx| playback.step(-1, cx))),
                    )
                    .child(play_button(
                        playing,
                        enabled,
                        act(|playback, cx| playback.toggle(cx)),
                        window,
                        cx,
                    ))
                    .child(
                        skip("pocket-next", Icon::SkipForwardFilled, "Next")
                            .on_click(act(|playback, cx| playback.step(1, cx))),
                    ),
            )
            .child(
                mode(
                    "pocket-repeat",
                    repeat_icon,
                    repeat != RepeatMode::Off,
                    repeat_tip,
                )
                .on_click(act(|playback, cx| playback.cycle_repeat(cx))),
            )
    }

    fn volume(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let playback = self.playback.read(cx);
        let boost = self
            .library
            .read(cx)
            .shell()
            .settings
            .playback
            .volume_boost_enabled;
        no_drag(div()).child(VolumeLine {
            volume: playback.volume(),
            max: if boost { 2.0 } else { 1.0 },
            muted: playback.is_muted(),
            playback: self.playback.clone(),
        })
    }

    fn up_next_section(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.refresh_up_next(cx);
        if self.up_next.is_empty() {
            return None;
        }
        let rows = self.up_next.iter().map(|(item, track)| UpNextRow {
            item_id: item.clone(),
            track: track.clone(),
            playback: self.playback.clone(),
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(theme::SPACE_2))
                .child(section_label("Up Next"))
                .children(rows)
                .into_any_element(),
        )
    }

    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .mx(px(-theme::SPACE_3))
            .child(footer_button(
                "pocket-open",
                "Open Playhead",
                cx.listener(|_, _, _, cx| cx.emit(PocketEvent::OpenApp)),
            ))
            .child(footer_button(
                "pocket-mini",
                "Mini Player",
                cx.listener(|_, _, _, cx| cx.emit(PocketEvent::MiniPlayer)),
            ))
    }
}

fn section_label(text: &'static str) -> impl IntoElement {
    div()
        .text_style(TextStyle::Caption)
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .text_color(theme::faint())
        .child(text)
}

fn divider() -> impl IntoElement {
    div().h(px(1.0)).w_full().bg(theme::hairline())
}

fn footer_button(
    id: &'static str,
    label: &'static str,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px(px(theme::SPACE_3))
        .py(px(theme::SPACE_2))
        .rounded(px(theme::RADIUS_XS))
        .cursor_pointer()
        .text_style(TextStyle::Footnote)
        .text_color(theme::muted())
        .hover(|button| button.bg(theme::hover_tint()).text_color(theme::ink()))
        .on_click(on_click)
        .child(label)
}

impl Render for PocketPlayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.visible = true;
        self.schedule_cursor(window, cx);
        self.scrub_throttle.clear_pending();
        let track = self.playback.read(cx).track().cloned();
        let core = div()
            .flex()
            .flex_col()
            .gap(px(theme::SPACE_6))
            .child(self.header(track.as_ref(), cx))
            .child(self.progress(track.as_ref(), window, cx))
            .child(self.transport(window, cx))
            .child(self.volume(cx));
        if self.layout == Layout::Mini {
            return core.into_any_element();
        }
        let up_next = self.up_next_section(cx);
        div()
            .flex()
            .flex_col()
            .gap(px(theme::SPACE_6))
            .child(core)
            .children(up_next.map(|section| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::SPACE_5))
                    .child(divider())
                    .child(section)
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::SPACE_3))
                    .child(divider())
                    .child(self.footer(cx)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{cursor_changed, cursor_delays};

    #[test]
    fn a_late_audio_callback_wakes_the_cursor_without_waiting_a_whole_second() {
        let initial = (0.0, 0.0);
        for fallback in [false, true] {
            let delays = cursor_delays(fallback, 180.0, initial.1).unwrap();
            let samples = [initial, initial, (0.0, 1.0), (0.033, 1.0)];
            let first_redraw = delays
                .into_iter()
                .zip(samples)
                .scan(0, |elapsed, (delay, sample)| {
                    *elapsed += delay;
                    Some((*elapsed, sample))
                })
                .find(|(_, sample)| cursor_changed(initial, *sample));
            assert_eq!(first_redraw, Some((112, (0.0, 1.0))));
            assert!(delays.iter().sum::<u64>() < 1000);
        }
    }

    #[test]
    fn only_the_fallback_polls_during_steady_playback() {
        assert!(cursor_delays(false, 180.0, 1.0).is_none());
        assert!(cursor_delays(true, 180.0, 1.0).is_some());
        assert!(!cursor_changed((1.0, 1.0), (1.0, 1.0)));
        assert!(cursor_changed((1.0, 1.0), (1.001, 1.0)));
    }
}
