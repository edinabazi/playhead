//! The player section above the track list (`Player.tsx`): level meters, now playing, the
//! waveform with its time row, and the transport. It reads the playback and library stores and
//! sends every action back to them.

use gpui_kit::{
    canvas, deferred, div, prelude::*, px, AnyElement, Bounds, Context, ElementId, Entity,
    IntoElement, ParentElement, Pixels, Render, Styled, Window,
};
use playhead_model::actions::toggle_favorite;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use playhead_model::motion::Transition;
use playhead_model::{failure, format};

use super::error::PlaybackError;
use super::levels::LevelsMeter;
use super::levels_motion::LevelsMotion;
use super::loop_region::DragState;
use super::markers::MarkerLayer;
use super::now_playing::{NowPlaying, NowPlayingActions};
use super::signal_path::{SignalPathEvent, SignalPathPopover};
use super::sleep_button::SleepButton;
use super::sound::{SoundEvent, SoundPanel};
use super::transport::Transport;
use super::waveform::WaveformStrip;
use crate::features::tracks::row_menu::{self, RowMenuState};
use crate::features::tracks::TrackList;
use crate::stores::{LibraryStore, LyricsStore, PlaybackStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::menu::{self, MenuMotion, Placement};
use crate::widgets::motion::{self, Track};
use crate::window as frame;

const REOPEN_GUARD: Duration = Duration::from_millis(300);

pub struct Player {
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    lyrics: Entity<LyricsStore>,
    tracks: Entity<TrackList>,
    levels: Entity<LevelsMeter>,
    markers: Entity<MarkerLayer>,
    sound: Option<Entity<SoundPanel>>,
    /// The Sound panel playing its exit, with the close it belongs to.
    sound_exit: Option<(Entity<SoundPanel>, u64)>,
    sound_closes: u64,
    loop_drag: DragState,
    /// When the Sound panel last closed from a click outside it; the same click on the Sound
    /// button must not open it again.
    sound_closed_at: Option<Instant>,
    signal_path: Option<Entity<SignalPathPopover>>,
    signal_path_closed_at: Option<Instant>,
    levels_motion: LevelsMotion,
    /// The Sound button and this section, measured while they prepaint, to hang the panel.
    sound_anchor: Rc<Cell<Bounds<Pixels>>>,
    section: Rc<Cell<Bounds<Pixels>>>,
    compact: bool,
}

impl Player {
    pub fn new(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        lyrics: Entity<LyricsStore>,
        tracks: Entity<TrackList>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&playback, |_, _, cx| cx.notify()).detach();
        cx.observe(&lyrics, |_, _, cx| cx.notify()).detach();
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        let levels = cx.new(|cx| LevelsMeter::new(playback.clone(), cx));
        let markers = cx.new(|_| MarkerLayer::new(library.clone(), playback.clone()));
        let levels_open = library.read(cx).shell().settings.level_meters_shown();
        Self {
            library,
            playback,
            lyrics,
            tracks,
            levels,
            markers,
            sound: None,
            sound_exit: None,
            sound_closes: 0,
            loop_drag: DragState::default(),
            sound_closed_at: None,
            signal_path: None,
            signal_path_closed_at: None,
            levels_motion: LevelsMotion::new(levels_open),
            sound_anchor: Rc::default(),
            section: Rc::default(),
            compact: false,
        }
    }

    pub fn set_compact(&mut self, compact: bool, cx: &mut Context<Self>) {
        if self.compact != compact {
            self.compact = compact;
            cx.notify();
        }
    }

    /// `SoundPanel.tsx`'s spring, for every property including opacity.
    fn sound_spring() -> Transition {
        Transition::physics(520.0, 36.0, 0.6)
    }

    /// Closes the panel, which stays drawn while it rises 4 px and fades out.
    fn close_sound(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.sound.take() else {
            return;
        };
        self.sound_closes += 1;
        let close = self.sound_closes;
        self.sound_exit = Some((panel, close));
        let length = Duration::from_secs_f64(Self::sound_spring().length(0.0));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(length).await;
            let _ = this.update(cx, |this, cx| {
                if this.sound_exit.as_ref().is_some_and(|(_, at)| *at == close) {
                    this.sound_exit = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn toggle_sound(&mut self, cx: &mut Context<Self>) {
        if self.sound.is_some() {
            self.close_sound(cx);
        } else {
            if self
                .sound_closed_at
                .is_some_and(|at| at.elapsed() < REOPEN_GUARD)
            {
                return;
            }
            let panel =
                cx.new(|cx| SoundPanel::new(self.library.clone(), self.playback.clone(), cx));
            cx.subscribe(&panel, |this, _, SoundEvent::Close, cx| {
                this.close_sound(cx);
                this.sound_closed_at = Some(Instant::now());
            })
            .detach();
            self.sound = Some(panel);
        }
        cx.notify();
    }

    pub fn toggle_signal_path(&mut self, cx: &mut Context<Self>) {
        if self.signal_path.is_some() {
            self.signal_path = None;
        } else {
            if self
                .signal_path_closed_at
                .is_some_and(|at| at.elapsed() < REOPEN_GUARD)
            {
                return;
            }
            let popover = cx.new(|cx| SignalPathPopover::new(self.playback.clone(), cx));
            cx.subscribe(&popover, |this, _, SignalPathEvent::Close, cx| {
                this.signal_path = None;
                this.signal_path_closed_at = Some(Instant::now());
                cx.notify();
            })
            .detach();
            self.signal_path = Some(popover);
        }
        cx.notify();
    }

    fn now_playing(&self, cx: &mut Context<Self>) -> NowPlaying {
        let library_ref = self.library.read(cx);
        let shell = library_ref.shell();
        let track = self.playback.read(cx).track().cloned();
        let id = track
            .as_ref()
            .map(|track| track.id.clone())
            .unwrap_or_default();
        let tags = shell
            .tags
            .iter()
            .filter(|tag| tag.track_ids.contains(&id))
            .map(|tag| tag.name.clone())
            .collect();
        let sound = shell.settings.sound();
        let sound_active = self.sound.is_some()
            || sound.equalizer.enabled
            || (sound.playback_rate - 1.0).abs() > f64::EPSILON;
        let (library, playback, this) = (self.library.clone(), self.playback.clone(), cx.entity());
        let (lyrics, tracks) = (self.lyrics.clone(), self.tracks.clone());
        let favorite_id = id.clone();
        let menu_track = track.clone();
        let library_mode =
            shell.settings.library.mode == playhead_model::settings::LibraryMode::Library;
        NowPlaying {
            favorite: !id.is_empty() && library_ref.is_favorite(&id),
            track,
            tags,
            sound_active,
            levels_open: shell.settings.level_meters_shown(),
            tools: shell.settings.appearance.tools,
            sleep: SleepButton {
                sleep: self.playback.read(cx).sleep_timer(),
                playback: self.playback.clone(),
            },
            sound_anchor: self.sound_anchor.clone(),
            lyrics_open: self.lyrics.read(cx).is_open(),
            actions: NowPlayingActions {
                sound: Box::new(move |_, _, cx| {
                    this.update(cx, |player, cx| player.toggle_sound(cx))
                }),
                levels: Box::new(move |_, _, cx| {
                    playback.update(cx, |playback, cx| playback.toggle_levels(cx))
                }),
                lyrics: Box::new(move |_, _, cx| lyrics.update(cx, |lyrics, cx| lyrics.toggle(cx))),
                favorite: Box::new(move |_, _, cx| {
                    if favorite_id.is_empty() {
                        return;
                    }
                    let id = favorite_id.clone();
                    library.update(cx, |library, cx| {
                        library.update(cx, |shell| toggle_favorite(shell, &id))
                    });
                }),
                context_menu: Box::new(move |event, window, cx| {
                    let Some(track) = menu_track.as_ref() else {
                        return;
                    };
                    let state = RowMenuState {
                        track_id: track.id.clone(),
                        in_playlist: None,
                        in_tag: None,
                        file_actions: !track.is_remote(),
                        library_mode,
                    };
                    let list = tracks.clone();
                    menu::open(
                        "player-track-menu",
                        Placement::Pointer(event.position),
                        MenuMotion::None,
                        move |cx| row_menu::spec(&list, &state, cx),
                        window,
                        cx,
                    );
                }),
            },
        }
    }

    fn waveform(&self, cx: &mut Context<Self>) -> AnyElement {
        let playback = self.playback.read(cx);
        let status = playback.status().clone();
        let track = playback.track().cloned();
        let duration = if status.duration > 0.0 {
            status.duration
        } else {
            track.as_ref().map_or(0.0, |track| track.duration)
        };
        let progress = if duration > 0.0 {
            (status.position / duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let error = playback.error().map(failure::classify);
        let strip = WaveformStrip {
            waveform: if error.is_some() {
                None
            } else {
                playback.waveform().cloned()
            },
            progress,
            markers: self.markers.clone(),
            duration,
            loading: status.loading || playback.waveform().is_none(),
            track_id: track.as_ref().map(|track| track.id.clone()),
            has_track: track.is_some(),
            section: playback.section(),
            drag: self.loop_drag.clone(),
            playback: self.playback.clone(),
        };
        let retry = self.playback.clone();
        // The waveform is a canvas in Electron, and canvases never drag the window.
        frame::no_drag(div())
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .child(strip)
                    .children(error.map(|failure| PlaybackError {
                        failure,
                        on_retry: Box::new(move |_, _, cx| {
                            retry.update(cx, |playback, cx| playback.retry(cx))
                        }),
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt(px(theme::SPACE_2))
                    .text_style(TextStyle::Caption)
                    .text_color(theme::muted())
                    .child(format::duration(status.position))
                    .child(format::duration(duration)),
            )
            .into_any_element()
    }

    fn transport(&self, cx: &mut Context<Self>) -> Transport {
        let playback = self.playback.read(cx);
        let shell = self.library.read(cx).shell();
        let status = playback.status();
        let session = &shell.settings.session;
        let entity = cx.entity();
        Transport {
            info: playback
                .track()
                .map(|track| format::track_info(track).join(" · "))
                .unwrap_or_default(),
            has_track: playback.track().is_some(),
            playing: playback.is_playing(),
            loading: status.loading,
            shuffle: session.shuffle_enabled,
            repeat: session.repeat_mode,
            limiter: playback.limiter_active(),
            boost: shell.settings.playback.volume_boost_enabled,
            volume: playback.volume(),
            muted: playback.is_muted(),
            compact: self.compact,
            on_info_click: Some(Rc::new(move |_, _, cx| {
                entity.update(cx, |this, cx| this.toggle_signal_path(cx));
            })),
            playback: self.playback.clone(),
        }
    }
}

impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let levels_open = self.library.read(cx).shell().settings.level_meters_shown();
        let strip = self.levels_motion.frame(levels_open, cx);
        if strip.animating {
            window.request_animation_frame();
        }
        if strip.shown {
            self.levels
                .update(cx, |levels, cx| levels.ensure_running(cx));
        } else {
            self.levels.update(cx, |levels, _| levels.reset());
        }
        // The panel hangs 8 px under the Sound button, right edges lined up, measured in this
        // section on the last frame.
        let (button, section) = (self.sound_anchor.get(), self.section.get());
        let sound_top = f32::from(button.bottom() - section.top()) + theme::SPACE_3;
        let sound_right = f32::from(section.right() - button.right());
        let springs = || {
            vec![
                Track::movement(Self::sound_spring()),
                Track::fade(Self::sound_spring()),
            ]
        };
        // Settings can take the Sound panel away while it is open.
        if !self.library.read(cx).shell().settings.appearance.tools.equalizer {
            self.sound = None;
        }
        let entering = self.sound.clone().map(|panel| {
            // `SoundPanel.tsx`: drops 6 px into place as it fades in.
            motion::together(
                sound_layer(panel, sound_top, sound_right),
                "sound-panel-in",
                springs(),
                cx,
                move |wrapper, index, p| match index {
                    0 => wrapper.top(px(sound_top - 6.0 * (1.0 - p))),
                    _ => wrapper.opacity(p.clamp(0.0, 1.0)),
                },
            )
        });
        let leaving = self.sound_exit.clone().map(|(panel, close)| {
            // Exits to `{ opacity: 0, y: -4 }` on the same spring.
            motion::together(
                sound_layer(panel, sound_top, sound_right),
                ElementId::NamedInteger("sound-panel-out".into(), close),
                springs(),
                cx,
                move |wrapper, index, p| match index {
                    0 => wrapper.top(px(sound_top - 4.0 * p)),
                    _ => wrapper.opacity(1.0 - p.clamp(0.0, 1.0)),
                },
            )
        });
        // Deferred so they paint above the track list below the player.
        let sound = leaving
            .into_iter()
            .chain(entering)
            .map(|layer| deferred(layer).with_priority(1));
        let signal_popover = self.signal_path.clone().map(|popover| {
            let section_h = f32::from(section.size.height);
            deferred(
                div()
                    .absolute()
                    .top(px(section_h + theme::SPACE_2))
                    .left_0()
                    .child(popover),
            )
            .with_priority(1)
        });
        let section = self.section.clone();
        let gap = if self.compact {
            theme::SPACE_5
        } else {
            PLAYER_GAP
        };
        frame::drag_region(div())
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            // One rhythm between the title row, the waveform and the transport.
            .gap(px(gap))
            .child(
                canvas(move |bounds, _, _| section.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .when(strip.shown && !self.compact, |section| {
                section.child(
                    div()
                        .flex_none()
                        .h(px(strip.height))
                        .mb(px(strip.margin))
                        .overflow_hidden()
                        .opacity(strip.opacity)
                        .child(self.levels.clone()),
                )
            })
            .child(self.now_playing(cx))
            .child(self.waveform(cx))
            .child(self.transport(cx))
            .children(sound)
            .children(signal_popover)
    }
}

/// The space between the player's rows, and from the player to the page below it.
pub const PLAYER_GAP: f32 = theme::SPACE_6;

fn sound_layer(panel: Entity<SoundPanel>, top: f32, right: f32) -> gpui_kit::Div {
    div().absolute().top(px(top)).right(px(right)).child(panel)
}
