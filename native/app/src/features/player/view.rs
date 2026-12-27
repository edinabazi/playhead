//! The player section above the track list (`Player.tsx`): level meters, now playing, the
//! waveform with its time row, and the transport. It reads the playback and library stores and
//! sends every action back to them. The Sound button opens the Sound card at the window's right
//! edge (`SoundDock`), which the root view lays out.

use gpui_kit::{
    canvas, deferred, div, prelude::*, px, Bounds, Context, Entity, IntoElement, ParentElement,
    Pixels, Render, Styled, Window,
};
use playhead_model::actions::toggle_favorite;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use playhead_model::format;

use super::cast_button::CastButton;
use super::comment_composer::CommentComposer;
use super::levels::LevelsMeter;
use super::levels_motion::LevelsMotion;
use super::now_playing::{NowPlaying, NowPlayingActions};
use super::signal_path::{SignalPathEvent, SignalPathPopover};
use super::sleep_button::SleepButton;
use super::sound::SoundDock;
use super::transport::Transport;
use super::waveform_view::WaveformView;
use crate::features::tracks::row_menu::{self, RowMenuState};
use crate::features::tracks::{RowAction, TrackList};
use crate::stores::{IntegrationsStore, LibraryStore, LyricsStore, PlaybackStore};
use crate::theme;
use crate::widgets::menu::{self, MenuMotion, Placement};
use crate::window as frame;

const REOPEN_GUARD: Duration = Duration::from_millis(300);

/// Non-position state of `PlaybackStore` that affects what `Player` (NowPlaying + Transport)
/// renders, so routine 1 Hz elapsed-second ticks never force `Player` to re-render.
#[derive(Clone, Debug, PartialEq)]
struct PlayerSnapshot {
    track_id: Option<String>,
    track_changed_at_bits: Option<u64>,
    bpm: Option<f64>,
    bit_rate: Option<f64>,
    playing: bool,
    loading: bool,
    limiter: bool,
    volume_bits: u64,
    muted: bool,
    sleep: Option<playhead_model::sleep::SleepTimer>,
    is_preview: bool,
    is_casting: bool,
    cast_label: Option<String>,
    cast_discovering: bool,
    cast_devices_len: usize,
    output_device: Option<String>,
    output_devices_len: usize,
    error: Option<String>,
}

impl PlayerSnapshot {
    fn of(pb: &PlaybackStore) -> Self {
        let status = pb.status();
        Self {
            track_id: pb.track().map(|t| t.id.clone()),
            track_changed_at_bits: pb.track_changed_at().map(f64::to_bits),
            bpm: pb.track().and_then(|t| t.bpm),
            bit_rate: pb.track().and_then(|t| t.bit_rate),
            playing: pb.is_playing(),
            loading: status.loading,
            limiter: pb.limiter_active(),
            volume_bits: pb.volume().to_bits(),
            muted: pb.is_muted(),
            sleep: pb.sleep_timer(),
            is_preview: pb.is_preview(),
            is_casting: pb.is_casting(),
            cast_label: pb.active_cast_label(),
            cast_discovering: pb.is_discovering_cast(),
            cast_devices_len: pb.cast_devices().len(),
            output_device: pb.selected_output_device().map(str::to_string),
            output_devices_len: pb.output_devices().len(),
            error: pb.error().map(str::to_string),
        }
    }
}

pub struct Player {
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    integrations: Entity<IntegrationsStore>,
    lyrics: Entity<LyricsStore>,
    tracks: Entity<TrackList>,
    levels: Entity<LevelsMeter>,
    waveform: Entity<WaveformView>,
    comment_composer: Entity<CommentComposer>,
    sound: Entity<SoundDock>,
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
    /// Last prepainted height of the player section, so modal overlays can keep `Player` cached
    /// without re-laying out its tree on every dialog redraw.
    pub fn measured_height(&self) -> f32 {
        f32::from(self.section.get().size.height)
    }

    pub fn new(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        lyrics: Entity<LyricsStore>,
        tracks: Entity<TrackList>,
        sound: Entity<SoundDock>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&sound, |_, _, cx| cx.notify()).detach();
        let mut last_playback = PlayerSnapshot::of(playback.read(cx));
        cx.observe(&playback, move |_, playback, cx| {
            let next = PlayerSnapshot::of(playback.read(cx));
            if next != last_playback {
                last_playback = next;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&lyrics, |_, _, cx| cx.notify()).detach();
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        let integrations = playback.read(cx).integrations().clone();
        cx.observe(&integrations, |_, _, cx| cx.notify()).detach();
        let levels = cx.new(|cx| LevelsMeter::new(playback.clone(), cx));
        let waveform = cx.new(|cx| {
            WaveformView::new(library.clone(), playback.clone(), integrations.clone(), cx)
        });
        let comment_composer =
            cx.new(|cx| CommentComposer::new(playback.clone(), integrations.clone(), cx));
        let levels_open = library.read(cx).shell().settings.level_meters_shown();
        Self {
            library,
            playback,
            integrations,
            lyrics,
            tracks,
            levels,
            waveform,
            comment_composer,
            sound,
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
                    let mut info = format::track_info(track, &shell.settings.dj);
                    if playback.is_preview() {
                        preview_info(&mut info);
                    }
                    info
                })
                .unwrap_or_default(),
            keep_bitrate_and_bpm: shell.settings.dj.keep_bitrate_and_bpm,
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
            .update(cx, |levels, cx| levels.set_visible(strip.shown, !strip.animating, cx));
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
            // Dialogs cache the player as a layout root, without parent flex stretching.
            .w_full()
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
            .child(self.waveform.clone())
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
