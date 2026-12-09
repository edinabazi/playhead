//! The player section above the track list (`Player.tsx`): level meters, now playing, the
//! waveform with its time row, and the transport. It reads the playback and library stores and
//! sends every action back to them. The Sound button opens the Sound card at the window's right
//! edge (`SoundDock`), which the root view lays out.

use gpui_kit::{
    canvas, deferred, div, prelude::*, px, AnyElement, Bounds, Context, Entity, IntoElement,
    ParentElement, Pixels, Render, Styled, Window,
};
use playhead_model::actions::toggle_favorite;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use playhead_model::{failure, format};

use super::cast_button::CastButton;
use super::comment_composer::CommentComposer;
use super::comments::CommentLayer;
use super::error::PlaybackError;
use super::levels::LevelsMeter;
use super::levels_motion::LevelsMotion;
use super::loop_region::DragState;
use super::markers::MarkerLayer;
use super::now_playing::{NowPlaying, NowPlayingActions};
use super::signal_path::{SignalPathEvent, SignalPathPopover};
use super::sleep_button::SleepButton;
use super::sound::SoundDock;
use super::transport::Transport;
use super::waveform::{ScrubPreview, WaveformStrip};
use crate::features::tracks::row_menu::{self, RowMenuState};
use crate::features::tracks::{RowAction, TrackList};
use crate::stores::{IntegrationsStore, LibraryStore, LyricsStore, PlaybackStore};
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::menu::{self, MenuMotion, Placement};
use crate::window as frame;

const REOPEN_GUARD: Duration = Duration::from_millis(300);

pub struct Player {
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    integrations: Entity<IntegrationsStore>,
    lyrics: Entity<LyricsStore>,
    tracks: Entity<TrackList>,
    levels: Entity<LevelsMeter>,
    markers: Entity<MarkerLayer>,
    comments: Entity<CommentLayer>,
    comment_composer: Entity<CommentComposer>,
    sound: Entity<SoundDock>,
    loop_drag: DragState,
    scrub: Entity<Option<ScrubPreview>>,
    signal_path: Option<Entity<SignalPathPopover>>,
    signal_path_closed_at: Option<Instant>,
    levels_motion: LevelsMotion,
    /// This section, measured while it prepaints, to hang the signal-path popover.
    section: Rc<Cell<Bounds<Pixels>>>,
    /// Available width of the left transport slot, measured on prepaint so the Signal Path
    /// trigger wraps tightly around the fitted text instead of spanning the full flex slot.
    info_slot_width: Rc<Cell<Pixels>>,
}

impl Player {
    pub fn new(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        lyrics: Entity<LyricsStore>,
        tracks: Entity<TrackList>,
        sound: Entity<SoundDock>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&sound, |_, _, cx| cx.notify()).detach();
        cx.observe(&playback, |_, _, cx| cx.notify()).detach();
        cx.observe(&lyrics, |_, _, cx| cx.notify()).detach();
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        let integrations = playback.read(cx).integrations().clone();
        cx.observe(&integrations, |_, _, cx| cx.notify()).detach();
        let levels = cx.new(|cx| LevelsMeter::new(playback.clone(), cx));
        let markers = cx.new(|_| MarkerLayer::new(library.clone(), playback.clone()));
        let comments =
            cx.new(|cx| CommentLayer::new(library.clone(), playback.clone(), integrations.clone(), cx));
        let comment_composer =
            cx.new(|cx| CommentComposer::new(playback.clone(), integrations.clone(), cx));
        let levels_open = library.read(cx).shell().settings.level_meters_shown();
        let scrub = cx.new(|_| None);
        cx.observe(&scrub, |_, _, cx| cx.notify()).detach();
        Self {
            library,
            playback,
            integrations,
            lyrics,
            tracks,
            levels,
            markers,
            comments,
            comment_composer,
            sound,
            loop_drag: DragState::default(),
            scrub,
            signal_path: None,
            signal_path_closed_at: None,
            levels_motion: LevelsMotion::new(levels_open),
            section: Rc::default(),
            info_slot_width: Rc::new(Cell::new(px(0.0))),
        }
    }

    pub fn toggle_sound(&mut self, cx: &mut Context<Self>) {
        self.sound.update(cx, |dock, cx| dock.toggle(cx));
        let open = self.sound.read(cx).is_open();
        crate::telemetry::track(
            &self.library,
            "sound_panel_toggled",
            crate::telemetry::props([("open", serde_json::Value::Bool(open))]),
            cx,
        );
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
            crate::telemetry::track(&self.library, "signal_path_opened", Default::default(), cx);
        }
        cx.notify();
    }

    fn now_playing(&self, cx: &mut Context<Self>) -> NowPlaying {
        let library_ref = self.library.read(cx);
        let shell = library_ref.shell();
        let playback_ref = self.playback.read(cx);
        let track = playback_ref.track().cloned();
        let track_changed_at = playback_ref.track_changed_at();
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
        let sound_open = self.sound.read(cx).is_open();
        let (library, playback, integrations, this) = (
            self.library.clone(),
            self.playback.clone(),
            self.integrations.clone(),
            cx.entity(),
        );
        let (lyrics, tracks) = (self.lyrics.clone(), self.tracks.clone());
        let favorite_id = id.clone();
        let favorite_track = track.clone();
        let sc_like_sync = shell.settings.soundcloud.like_sync_enabled
            && integrations.read(cx).soundcloud().connected;
        let is_favorite = !id.is_empty()
            && (library_ref.is_favorite(&id)
                || (sc_like_sync
                    && track.as_ref().is_some_and(|t| t.is_soundcloud())
                    && integrations.read(cx).is_soundcloud_liked(&id)));
        let (reveal_id, reveal_list) = (id.clone(), self.tracks.clone());
        let menu_track = track.clone();
        let library_mode =
            shell.settings.library.mode == playhead_model::settings::LibraryMode::Library;
        NowPlaying {
            favorite: is_favorite,
            track,
            track_changed_at,
            tags,
            sound_open,
            levels_open: shell.settings.level_meters_shown(),
            tools: shell.settings.appearance.tools,
            cast: CastButton {
                playback: self.playback.clone(),
            },
            comment_composer: self.comment_composer.clone(),
            sleep: SleepButton {
                sleep: self.playback.read(cx).sleep_timer(),
                playback: self.playback.clone(),
            },
            lyrics_open: self.lyrics.read(cx).is_open(),
            actions: NowPlayingActions {
                reveal: Box::new(move |_, _, cx| {
                    if reveal_id.is_empty() {
                        return;
                    }
                    let id = reveal_id.clone();
                    reveal_list.update(cx, |list, cx| list.run(RowAction::ShowInList(id), cx));
                }),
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
                    let sync_sc = favorite_track.as_ref().is_some_and(|t| t.is_soundcloud())
                        && integrations.read(cx).soundcloud().connected
                        && library.read(cx).shell().settings.soundcloud.like_sync_enabled;
                    if let Some(track) = favorite_track.clone().filter(|_| sync_sc) {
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
                }),
                context_menu: Box::new(move |event, window, cx| {
                    let Some(track) = menu_track.as_ref() else {
                        return;
                    };
                    if crate::stores::playback::is_external_track_id(&track.id) {
                        let path = track.path.clone();
                        menu::open(
                            "player-track-menu",
                            Placement::Pointer(event.position),
                            MenuMotion::None,
                            move |_| row_menu::external_file_spec(path.clone()),
                            window,
                            cx,
                        );
                        return;
                    }
                    let state = RowMenuState {
                        track_id: track.id.clone(),
                        in_playlist: None,
                        in_soundcloud_playlist: None,
                        in_tag: None,
                        file_actions: !track.is_remote(),
                        is_soundcloud: track.is_soundcloud(),
                        library_mode,
                        in_player: true,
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
        let track_id = track.as_ref().map(|track| track.id.clone());
        let scrub_fraction = self
            .scrub
            .read(cx)
            .as_ref()
            .filter(|preview| preview.track_id == track_id)
            .map(|preview| preview.fraction);
        let display_position = scrub_fraction.map_or(status.position, |at| at * duration);
        let progress = if let Some(at) = scrub_fraction {
            at.clamp(0.0, 1.0) as f32
        } else if duration > 0.0 {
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
            waveform_arrived_at: playback.waveform_arrived_at(),
            progress,
            markers: self.markers.clone(),
            comments: self.comments.clone(),
            duration,
            loading: status.loading || playback.waveform().is_none(),
            track_id,
            has_track: track.is_some(),
            section: playback.section(),
            section_bars: playback.section_bars(),
            marker_range: {
                let range = playback.active_marker_range(cx);
                range.is_active().then_some(range)
            },
            drag: self.loop_drag.clone(),
            scrub: self.scrub.clone(),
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
                    .child(format::duration(display_position))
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
                .map(|track| {
                    let mut info = format::track_info(track, shell.settings.dj.bpm_range);
                    if playback.is_preview() {
                        preview_info(&mut info);
                    }
                    info
                })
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
            compact: false,
            on_info_click: Some(Rc::new(move |_, _, cx| {
                entity.update(cx, |this, cx| this.toggle_signal_path(cx));
            })),
            info_slot_width: self.info_slot_width.clone(),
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
        self.levels
            .update(cx, |levels, cx| levels.set_visible(strip.shown, cx));
        let section = self.section.get();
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
        frame::drag_region(div())
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            // One rhythm between the title row, the waveform and the transport.
            .gap(px(PLAYER_GAP))
            .child(
                canvas(move |bounds, _, _| section.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .when(strip.shown, |section| {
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
            .children(signal_popover)
    }
}

/// The space between the player's rows, and from the player to the page below it.
pub const PLAYER_GAP: f32 = theme::SPACE_6;

/// SoundCloud gives this account only a 30-second preview of the track: the info line says so
/// first, in place of "Sourced from SoundCloud", and keeps it when the line runs short.
fn preview_info(info: &mut Vec<format::InfoPart>) {
    info.retain(|part| part.kind != format::InfoKind::Format);
    info.insert(
        0,
        format::InfoPart {
            kind: format::InfoKind::Format,
            text: "30-second SoundCloud preview".into(),
        },
    );
}
