//! What is playing: the engine, the queue it plays from, the waveform and errors. Mirrors the
//! playback half of `App.tsx` (`selectTrack`, previous/next, on-end) on top of `playhead-model`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{Context, Entity, EventEmitter, Subscription, Task};
use playhead_model::navigation::{self, NextTrack};
use playhead_model::playback_loop::PlaybackLoop;
use playhead_model::player::{Player, PlayerStatus};
use playhead_model::records::LibraryTrack;
use playhead_model::runtime::RuntimeState;
use playhead_model::settings::QueueSource;
use playhead_model::shell::LibraryShell;
use playhead_model::sleep::SleepTimer;
use playhead_model::waveform::Waveform;
use playhead_model::{positions, queue, source};

use super::library::LibraryStore;

mod analysis;
mod controls;
mod events;
mod queue_edits;

pub use queue_edits::QueuePosition;

const POLL: Duration = Duration::from_millis(33);
const POSITION_SAVE: Duration = Duration::from_secs(5);
/// The LIM badge lights while the limiter takes off more than this, and for a moment after.
const LIMITER_ACTIVE_DB: f32 = -0.5;
const LIMITER_HOLD: Duration = Duration::from_millis(300);

pub enum PlaybackEvent {
    /// A different track was loaded; the list highlights and selects it.
    TrackChanged(String),
    /// The sleep timer stopped playback.
    SleepStopped,
}

pub struct PlaybackStore {
    library: Entity<LibraryStore>,
    player: Player,
    track: Option<LibraryTrack>,
    waveform: Option<Arc<Waveform>>,
    /// The waveform was decoded for this load rather than read from the cache.
    waveform_decoded: bool,
    error: Option<String>,
    runtime: RuntimeState,
    sleep: Option<SleepTimer>,
    limiter_at: Option<Instant>,
    /// The repeating section; it belongs to the track it was drawn on.
    section: Option<PlaybackLoop>,
    last_position_save: Instant,
    _waveform_task: Option<Task<()>>,
    /// Measured loudness per track this session, for volume normalisation.
    loudness: HashMap<String, f64>,
    /// Normalize volume and volume boost as last applied; a change re-applies the gain.
    normalization_settings: (bool, bool),
    /// Whether Settings offers the equalizer, to notice it being turned on or off.
    equalizer_tool: bool,
    _loudness_task: Option<Task<()>>,
    _settings: Subscription,
    _poll: Task<()>,
}

impl EventEmitter<PlaybackEvent> for PlaybackStore {}

impl PlaybackStore {
    pub fn new(library: Entity<LibraryStore>, cx: &mut Context<Self>) -> Self {
        let runtime = RuntimeState::load(&library.read(cx).paths().native_runtime());
        let mut player = Player::new();
        let settings = library.read(cx).shell().settings.sound();
        let equalizer_tool = library.read(cx).shell().settings.appearance.tools.equalizer;
        player.set_volume(runtime.volume, &settings);
        player.set_muted(runtime.muted, &settings);
        player.set_rate(settings.playback_rate, settings.preserve_pitch);
        let poll = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(POLL).await;
            if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                break;
            }
        });
        let settings_observer = cx.observe(&library, |this, _, cx| {
            this.normalization_changed(cx);
            this.tools_changed(cx);
        });
        let mut this = Self {
            library,
            player,
            track: None,
            waveform: None,
            waveform_decoded: false,
            error: None,
            runtime,
            sleep: None,
            limiter_at: None,
            section: None,
            last_position_save: Instant::now(),
            _waveform_task: None,
            loudness: HashMap::new(),
            normalization_settings: (settings.normalize_volume, settings.volume_boost_enabled),
            equalizer_tool,
            _loudness_task: None,
            _settings: settings_observer,
            _poll: poll,
        };
        this.restore_session(cx);
        this
    }

    pub fn status(&self) -> &PlayerStatus {
        self.player.status()
    }

    pub fn track(&self) -> Option<&LibraryTrack> {
        self.track.as_ref()
    }

    pub fn waveform(&self) -> Option<&Arc<Waveform>> {
        self.waveform.as_ref()
    }

    /// Whether the waveform should wipe in: Electron only reveals one it had to decode.
    pub fn waveform_decoded(&self) -> bool {
        self.waveform_decoded
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn volume(&self) -> f64 {
        self.player.volume()
    }

    pub fn is_muted(&self) -> bool {
        self.player.is_muted()
    }

    pub fn section(&self) -> Option<PlaybackLoop> {
        self.section
    }

    pub fn set_section(&mut self, section: Option<PlaybackLoop>, cx: &mut Context<Self>) {
        if self.section != section {
            self.section = section;
            cx.notify();
        }
    }

    pub fn limiter_active(&self) -> bool {
        self.player.status().playing
            && self
                .limiter_at
                .is_some_and(|at| at.elapsed() < LIMITER_HOLD)
    }

    pub fn sleep_timer(&self) -> Option<SleepTimer> {
        self.sleep
    }

    pub fn set_sleep_timer(&mut self, timer: Option<SleepTimer>, cx: &mut Context<Self>) {
        self.sleep = timer;
        cx.notify();
    }

    fn shell<'a>(&self, cx: &'a Context<Self>) -> &'a LibraryShell {
        self.library.read(cx).shell()
    }

    /// Loads the last session's track paused at its remembered position.
    fn restore_session(&mut self, cx: &mut Context<Self>) {
        let shell = self.shell(cx);
        if !shell.settings.playback.restore_last_session {
            return;
        }
        let Some(id) = shell.settings.session.active_track_id.clone() else {
            return;
        };
        if let Ok(Some(track)) = self.library.read(cx).store().track(&id) {
            self.load(track, false, cx);
        }
    }

    /// Double-click in a list: the queue becomes that list from this track on.
    pub fn play_from_list(&mut self, track_id: &str, list: Vec<String>, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let Ok(Some(track)) = library.store().track(track_id) else {
            return;
        };
        let shell = library.shell();
        let shuffle = shell.settings.session.shuffle_enabled;
        let keys = if shuffle {
            library.store().shuffle_keys(&list).unwrap_or_default()
        } else {
            Default::default()
        };
        let queue_source = shell.selected_source.as_ref().map(|selected| QueueSource {
            kind: selected.kind,
            id: selected.id.clone(),
            path: selected.path.clone(),
            title: Some(source::title(shell, selected)),
        });
        let panel_open = shell.settings.session.queue.panel_open;
        let mut next = queue::build(&list, track_id, queue_source, &keys, shuffle);
        next.panel_open = panel_open;
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| shell.settings.session.queue = next)
        });
        self.load(track, true, cx);
    }

    /// Loads a track at its remembered position; the queue's active item follows it.
    pub fn load(&mut self, track: LibraryTrack, autoplay: bool, cx: &mut Context<Self>) {
        self.load_at(track, autoplay, None, cx);
    }

    fn load_at(
        &mut self,
        track: LibraryTrack,
        autoplay: bool,
        start: Option<f64>,
        cx: &mut Context<Self>,
    ) {
        self.remember_position(cx);
        let remember = self.shell(cx).settings.playback.remember_track_positions;
        let saved = self
            .shell(cx)
            .settings
            .session
            .track_positions
            .get(&track.id)
            .copied();
        let resume = if remember {
            positions::resume_position(saved, Some(track.duration))
        } else {
            0.0
        };
        let start = start.unwrap_or(resume);
        self.error = None;
        self.section = None;
        self.player.load(&track, start, autoplay);
        let id = track.id.clone();
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| {
                shell.settings.session.active_track_id = Some(id.clone());
                queue::set_active_track(&mut shell.settings.session.queue, &id);
            })
        });
        self.load_waveform(&track, cx);
        self.track = Some(track);
        cx.emit(PlaybackEvent::TrackChanged(id));
        cx.notify();
    }

    /// ↑/↓ in a list: plays the neighbour of the playing (or selected) track from the start,
    /// keeping the queue.
    pub fn play_adjacent(
        &mut self,
        list: &[String],
        selected: Option<&str>,
        direction: i32,
        cx: &mut Context<Self>,
    ) {
        let active = self.track.as_ref().map(|track| track.id.clone());
        let Some(index) =
            playhead_model::list::adjacent(list, active.as_deref(), selected, direction)
        else {
            return;
        };
        if let Ok(Some(track)) = self.library.read(cx).store().track(&list[index]) {
            self.load_at(track, true, Some(0.0), cx);
        }
    }

    /// Loads the current track again after a failure and plays it.
    /// Lets go of the playing track when it was removed from the library.
    pub fn forget(&mut self, removed: &[String], cx: &mut Context<Self>) {
        let Some(track) = &self.track else { return };
        if !removed.contains(&track.id) {
            return;
        }
        self.player.unload();
        self.track = None;
        self.waveform = None;
        self.error = None;
        self.section = None;
        cx.notify();
    }

    pub fn retry(&mut self, cx: &mut Context<Self>) {
        if let Some(track) = self.track.clone() {
            self.load(track, true, cx);
        }
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.track.is_none() {
            return;
        }
        self.player.toggle();
        self.remember_position(cx);
        cx.notify();
    }

    /// Seeks to a fraction of the track.
    pub fn seek_fraction(&mut self, fraction: f64, cx: &mut Context<Self>) {
        let duration = self.player.status().duration;
        if duration > 0.0 {
            self.player.seek(fraction.clamp(0.0, 1.0) * duration);
            cx.notify();
        }
    }

    /// Seeks to `seconds` (Now Playing's scrubber).
    pub fn seek_to(&mut self, seconds: f64, cx: &mut Context<Self>) {
        if self.track.is_some() {
            self.player.seek(seconds.max(0.0));
            cx.notify();
        }
    }

    /// The saved seek step, which the system's skip buttons use too.
    pub fn seek_step(&self, cx: &gpui_kit::App) -> f64 {
        self.library
            .read(cx)
            .shell()
            .settings
            .playback
            .seek_step_seconds
    }

    pub fn seek_by(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let position = self.player.status().position;
        self.player.seek(position + seconds);
        cx.notify();
    }

    pub fn step(&mut self, direction: i32, cx: &mut Context<Self>) {
        let shell = self.shell(cx);
        let session = &shell.settings.session;
        let active = self.track.as_ref().map(|track| track.id.as_str());
        let next = navigation::step(
            &session.queue,
            session.shuffle_enabled,
            &[],
            active,
            None,
            direction,
        );
        self.follow(next, true, cx);
    }

    fn follow(&mut self, next: NextTrack, autoplay: bool, cx: &mut Context<Self>) {
        let track_id = match next {
            NextTrack::QueueItem { item_id, track_id } => {
                self.library.update(cx, |library, cx| {
                    library.update_session(cx, |shell| {
                        shell.settings.session.queue.active_item_id = Some(item_id)
                    })
                });
                track_id
            }
            NextTrack::ListTrack(track_id) => track_id,
            NextTrack::Restart => {
                self.player.seek(0.0);
                self.player.play();
                return;
            }
            NextTrack::Stop => {
                self.player.pause();
                self.player.seek(0.0);
                cx.notify();
                return;
            }
        };
        if let Ok(Some(track)) = self.library.read(cx).store().track(&track_id) {
            self.load(track, autoplay, cx);
        }
    }

    /// Saves where the playing track is, when remembering positions is on (also on quit).
    pub fn remember_position(&mut self, cx: &mut Context<Self>) {
        let Some(track) = &self.track else { return };
        if !self.shell(cx).settings.playback.remember_track_positions {
            return;
        }
        let status = self.player.status();
        let (id, time, duration) = (track.id.clone(), status.position, status.duration);
        self.last_position_save = Instant::now();
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| {
                positions::remember(
                    &mut shell.settings.session.track_positions,
                    &id,
                    time,
                    Some(duration),
                )
            })
        });
    }
}
