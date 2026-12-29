//! What is playing: the engine, the queue it plays from, the waveform and errors. Mirrors the
//! playback half of `App.tsx` (`selectTrack`, previous/next, on-end) on top of `playhead-model`.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::StreamExt;
use gpui_kit::{Context, Entity, EventEmitter, Subscription, Task};
use playhead_core::cast::{CastDevice, CastSession};
use playhead_core::playback::{OutputDeviceInfo, SignalPath};
use playhead_core::playback_copy::PlaybackCopies;
use playhead_core::soundcloud::ResolvedStream;
use playhead_model::marker_range::MarkerRange;
use playhead_model::navigation::{self, NextTrack};
use playhead_model::playback_loop::PlaybackLoop;
use playhead_model::player::{Player, PlayerStatus};
use playhead_model::records::LibraryTrack;
use playhead_model::runtime::RuntimeState;
use playhead_model::settings::{QueueSource, ReplayGainMode};
use playhead_model::shell::LibraryShell;
use playhead_model::sleep::SleepTimer;
use playhead_model::waveform::Waveform;
use playhead_model::{positions, queue, source};

use super::integrations::IntegrationsStore;
use super::library::{LibraryEvent, LibraryStore};

mod analysis;
mod controls;
mod device_profile;
mod events;
mod network;
mod open_files;
mod phrases;
mod queue_edits;

pub use open_files::is_external_track_id;
pub use queue_edits::QueuePosition;

const POLL_ACTIVE: Duration = Duration::from_millis(33);
const POLL_IDLE: Duration = Duration::from_millis(250);
const POSITION_SAVE: Duration = Duration::from_secs(5);
/// The LIM badge lights while the limiter takes off more than this, and for a moment after.
const LIMITER_ACTIVE_DB: f32 = -0.5;
const LIMITER_HOLD: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, Debug)]
enum LoadStart {
    /// Start at the resolved start marker (or `0.0`).
    Fresh,
    /// Resume at the remembered position if enabled and non-zero, else the start marker.
    Resume,
    /// Load at an exact timestamp (e.g. retrying after an error).
    Exact(f64),
}

pub enum PlaybackEvent {
    /// A different track was loaded; the list highlights and selects it.
    TrackChanged(String),
    /// The sleep timer stopped playback.
    SleepStopped,
}

/// Tracks replaced sooner than this, in seconds, are being skipped past. Pressing Next at an
/// easy pace is slower, and each of those tracks draws its waveform in (#135).
const SKIP_PAST: f64 = 0.4;

fn skipped_past(last_change: Option<f64>, now: f64) -> bool {
    last_change.is_some_and(|last| now - last < SKIP_PAST)
}

pub struct PlaybackStore {
    library: Entity<LibraryStore>,
    integrations: Entity<IntegrationsStore>,
    player: Player,
    track: Option<LibraryTrack>,
    /// Motion-clock timestamp when `track` last switched to a different track id.
    track_changed_at: Option<f64>,
    /// The last track had barely come in when this one replaced it (`skipped_past`). Show this
    /// track without restarting the cover transition and 0.8 s waveform sweep (#119).
    rapid_skip: bool,
    play_id: u64,
    waveform: Option<Arc<Waveform>>,
    /// Motion-clock timestamp when `waveform` became available for the current track.
    waveform_arrived_at: Option<f64>,
    error: Option<String>,
    runtime: RuntimeState,
    sleep: Option<SleepTimer>,
    limiter_at: Option<Instant>,
    /// The repeating section; it belongs to the track it was drawn on.
    section: Option<PlaybackLoop>,
    /// Armed while playing ahead of the track's named end marker; disarmed if the user seeks
    /// past it so they can listen to the outro, or once it fires.
    marker_end_armed: bool,
    /// Last resolved end-marker timestamp for the active track, so live edits to markers or
    /// settings re-arm against the current playhead position.
    marker_end_seen: Option<f64>,
    waveform_seek: Option<WaveformSeek>,
    last_position_save: Instant,
    next_waveform: Option<analysis::UpcomingWaveform>,
    _pending_waveform_task: Option<Task<()>>,
    waveform_cancel: Option<Arc<AtomicBool>>,
    _waveform_task: Option<Task<()>>,
    /// Measured loudness per track this session, for volume normalisation.
    loudness: HashMap<String, f64>,
    /// Normalize volume, volume boost, and ReplayGain mode as last applied; a change re-applies gain.
    normalization_settings: (bool, bool, ReplayGainMode),
    /// Whether Settings offers the equalizer, to notice it being turned on or off.
    equalizer_tool: bool,
    loudness_cancel: Option<Arc<AtomicBool>>,
    _loudness_task: Option<Task<()>>,
    _settings: Subscription,
    _library_events: Subscription,
    /// Adaptive poll task: event-driven via engine waker, whole-second aligned during steady
    /// playback, 33 ms near loop/marker boundaries or loading, stopped completely at rest.
    poll: Option<Task<()>>,
    poll_gen: u64,
    _engine_events: Option<Task<()>>,
    idle_quiet_ticks: u8,
    /// Disk-backed staging copies for network/external drive playback fallback.
    copies: Arc<PlaybackCopies>,
    copy_attempted: bool,
    copy_cancel: Option<Arc<AtomicBool>>,
    _copy_task: Option<Task<()>>,
    /// Active DLNA / native macOS AirPlay 2 casting session and discovered LAN speakers.
    cast_session: Arc<Mutex<CastSession>>,
    cast_devices: Vec<CastDevice>,
    cast_device: Option<CastDevice>,
    cast_airplay: bool,
    cast_status: PlayerStatus,
    cast_discovering: bool,
    cast_playing: bool,
    _cast_discover_task: Option<Task<()>>,
    _cast_cmd_task: Option<Task<()>>,
    /// Local hardware output device selection (`None` = system default) and cached device list.
    output_device: Option<String>,
    output_devices: Vec<OutputDeviceInfo>,
    /// The device whose sound profile was last applied (see `device_profile`).
    profile_device: Option<String>,
    _output_scan_task: Option<Task<()>>,
    /// Temporary decoded WAV file used when casting OGG/Opus tracks over macOS AirPlay 2.
    airplay_wav_path: Option<std::path::PathBuf>,
    _airplay_transcode_task: Option<Task<()>>,
    /// Async SoundCloud stream resolution generation and in-flight task.
    sc_resolve_gen: u64,
    _sc_resolve_task: Option<Task<()>>,
    sc_preloading_id: Option<String>,
    _sc_bpm_task: Option<Task<()>>,
    /// Pre-resolved stream for the upcoming SoundCloud track (instant / gapless transition).
    sc_preloaded: Option<(String, ResolvedStream)>,
    _sc_preload_task: Option<Task<()>>,
    /// The SoundCloud track playing is only SoundCloud's 30-second preview.
    sc_preview: bool,
    /// True while resolving a SoundCloud stream that will start playing once resolved.
    sc_resolving_autoplay: bool,
    /// The loaded track and whether it has been added to Recently Played yet.
    play_recorded: Option<(String, bool)>,
    /// Last playback position and timestamp that triggered a UI `cx.notify()`, so 30 Hz engine
    /// polling doesn't force 30 full-window GPUI redraws/sec when the cursor moved less than 1 px.
    last_notified_position: f64,
    last_notified_at: Instant,
    /// Standalone audio files opened directly from the OS (not present in any library folder).
    external_tracks: HashMap<String, LibraryTrack>,
    last_external_open: Option<Instant>,
    pending_open_files: VecDeque<(Vec<PathBuf>, bool)>,
    _open_files_listener: Option<Task<()>>,
    _open_files_task: Option<Task<()>>,
    _integrations_sub: Subscription,
}

impl EventEmitter<PlaybackEvent> for PlaybackStore {}

impl PlaybackStore {
    pub fn new(
        library: Entity<LibraryStore>,
        integrations: Entity<IntegrationsStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let runtime = RuntimeState::load(&library.read(cx).paths().native_runtime());
        let mut player = Player::new();
        let settings = library.read(cx).shell().settings.sound();
        let equalizer_tool = library.read(cx).shell().settings.appearance.tools.equalizer;
        player.set_volume(runtime.volume, &settings);
        player.set_muted(runtime.muted, &settings);
        player.set_rate(settings.playback_rate, settings.preserve_pitch);
        player.set_crossfade(settings.crossfade_seconds);
        player.set_audiophile_config(&settings);
        if runtime.output_device.is_some() {
            player.set_output_device(runtime.output_device.clone());
        }
        let output_device = runtime.output_device.clone();
        let settings_observer = cx.observe(&library, |this, _, cx| {
            this.normalization_changed(cx);
            this.tools_changed(cx);
            let playback = this.shell(cx).settings.sound();
            this.player.set_crossfade(playback.crossfade_seconds);
            this.player.set_audiophile_config(&playback);
            this.sync_marker_range(cx);
            this.sync_gapless_next(cx);
        });
        let library_events = cx.subscribe(&library, |this, library, event, cx| match event {
            LibraryEvent::TracksChanged => {
                let Some(current) = this.track.as_ref() else {
                    return;
                };
                if current.is_soundcloud() {
                    return;
                }
                let id = current.id.clone();
                if let Ok(Some(updated)) = library.read(cx).store().track(&id) {
                    if this.track.as_ref() != Some(&updated) {
                        this.track = Some(updated);
                        cx.notify();
                    }
                }
            }
            LibraryEvent::TrackMetadataUpdated(updated) => {
                let Some(current) = this.track.as_ref() else {
                    return;
                };
                if let Some(replacement) = updated.iter().find(|t| t.id == current.id) {
                    if this.track.as_ref() != Some(replacement) {
                        this.track = Some(replacement.clone());
                        cx.notify();
                    }
                }
            }
            _ => {}
        });
        let integrations_observer = cx.observe(&integrations, |this, integrations, cx| {
            if let Some(track) = this.track.as_mut() {
                if track.is_soundcloud() && track.artwork.is_none() {
                    if let Some(updated) = integrations.read(cx).soundcloud_track(&track.id) {
                        if updated.artwork.is_some() {
                            track.artwork = updated.artwork.clone();
                            cx.notify();
                        }
                    }
                }
            }
        });
        let mut this = Self {
            library,
            integrations,
            player,
            track: None,
            track_changed_at: None,
            rapid_skip: false,
            play_id: 0,
            waveform: None,
            waveform_arrived_at: None,
            error: None,
            runtime,
            sleep: None,
            limiter_at: None,
            section: None,
            marker_end_armed: false,
            marker_end_seen: None,
            waveform_seek: None,
            last_position_save: Instant::now(),
            next_waveform: None,
            _pending_waveform_task: None,
            waveform_cancel: None,
            _waveform_task: None,
            loudness: HashMap::new(),
            normalization_settings: (
                settings.normalize_volume,
                settings.volume_boost_enabled,
                settings.replay_gain_mode,
            ),
            equalizer_tool,
            loudness_cancel: None,
            _loudness_task: None,
            _settings: settings_observer,
            _library_events: library_events,
            poll: None,
            poll_gen: 0,
            _engine_events: None,
            idle_quiet_ticks: 0,
            copies: Arc::new(PlaybackCopies::new(std::env::temp_dir())),
            copy_attempted: false,
            copy_cancel: None,
            _copy_task: None,
            cast_session: Arc::new(Mutex::new(CastSession::default())),
            cast_devices: Vec::new(),
            cast_device: None,
            cast_airplay: false,
            cast_status: PlayerStatus::default(),
            cast_discovering: false,
            cast_playing: false,
            _cast_discover_task: None,
            _cast_cmd_task: None,
            output_device,
            output_devices: Vec::new(),
            profile_device: None,
            _output_scan_task: None,
            airplay_wav_path: None,
            _airplay_transcode_task: None,
            sc_resolve_gen: 0,
            _sc_resolve_task: None,
            sc_preloading_id: None,
            _sc_bpm_task: None,
            sc_preloaded: None,
            _sc_preload_task: None,
            sc_preview: false,
            sc_resolving_autoplay: false,
            play_recorded: None,
            last_notified_position: -1.0,
            last_notified_at: Instant::now(),
            external_tracks: HashMap::new(),
            last_external_open: None,
            pending_open_files: VecDeque::new(),
            _open_files_listener: None,
            _open_files_task: None,
            _integrations_sub: integrations_observer,
        };
        let (wake_tx, mut wake_rx) = futures::channel::mpsc::unbounded::<()>();
        this.player.set_event_waker(Some(Arc::new(move || {
            let _ = wake_tx.unbounded_send(());
        })));
        this._engine_events = Some(cx.spawn(async move |this, cx| {
            while wake_rx.next().await.is_some() {
                while wake_rx.try_recv().is_ok() {}
                let ok = this.update(cx, |this, cx| this.wake_poll(cx)).is_ok();
                if !ok {
                    break;
                }
            }
        }));
        this.prune_external_session(cx);
        if !crate::platform::open_files::has_pending() {
            this.restore_session(cx);
        }
        this.listen_for_open_files(cx);
        this
    }

    pub fn external_track(&self, track_id: &str) -> Option<&LibraryTrack> {
        self.external_tracks.get(track_id)
    }

    pub fn integrations(&self) -> &Entity<IntegrationsStore> {
        &self.integrations
    }

    pub fn signal_path(&self) -> SignalPath {
        self.player.signal_path()
    }

    pub fn normalization_active(&self) -> bool {
        self.player.normalization_active()
    }

    /// Key for saving per-device EQ profiles: selected hardware device name, or live output
    /// device, or `"Default"` before the output opens.
    pub fn active_output_device_key(&self) -> String {
        if let Some(name) = self.output_device.as_deref().filter(|s| !s.is_empty()) {
            return name.to_string();
        }
        let live = self.player.signal_path().output_device;
        if !live.is_empty() {
            return live;
        }
        "Default".to_string()
    }

    pub(super) fn lookup_track(&self, track_id: &str, cx: &Context<Self>) -> Option<LibraryTrack> {
        self.library
            .read(cx)
            .store()
            .track(track_id)
            .ok()
            .flatten()
            .or_else(|| self.external_tracks.get(track_id).cloned())
            .or_else(|| self.integrations.read(cx).soundcloud_track(track_id).cloned())
    }

    /// Starts or resets the adaptive polling loop so state changes (play, seek, loop, engine
    /// events) are processed immediately while idle playback uses zero timers/CPU.
    pub(super) fn wake_poll(&mut self, cx: &mut Context<Self>) {
        self.idle_quiet_ticks = 0;
        self.poll_gen = self.poll_gen.wrapping_add(1);
        let gen = self.poll_gen;
        self.poll = Some(cx.spawn(async move |this, cx| loop {
            let delay = this
                .update(cx, |this, cx| {
                    if this.poll_gen != gen {
                        return None;
                    }
                    this.tick(cx)
                })
                .ok()
                .flatten();
            let Some(delay) = delay else {
                let _ = this.update(cx, |this, _| {
                    if this.poll_gen == gen {
                        this.poll = None;
                    }
                });
                break;
            };
            cx.background_executor().timer(delay).await;
        }));
    }

    pub fn status(&self) -> &PlayerStatus {
        if self.is_casting() {
            &self.cast_status
        } else {
            self.player.status()
        }
    }

    /// Live heard playback position extrapolated to now for smooth playhead rendering.
    pub fn live_position(&self) -> f64 {
        self.live_playback().0
    }

    /// Live heard `(position, advancing_rate)` extrapolated to now without consuming meter peaks.
    pub fn live_playback(&self) -> (f64, f64) {
        if self.is_casting() {
            let rate = if self.cast_status.playing { 1.0 } else { 0.0 };
            (self.cast_status.position, rate)
        } else {
            self.player.live_playback()
        }
    }

    /// Atomically reads and resets `(peak_left, peak_right, limiter_reduction_db)` directly from
    /// the audio engine for open level meters.
    pub fn take_peaks(&self) -> (f32, f32, f32) {
        if self.is_casting() {
            (0.0, 0.0, 0.0)
        } else {
            self.player.take_peaks()
        }
    }

    pub fn track(&self) -> Option<&LibraryTrack> {
        self.track.as_ref()
    }

    pub fn track_changed_at(&self) -> Option<f64> {
        self.track_changed_at.filter(|_| !self.rapid_skip)
    }

    pub fn waveform(&self) -> Option<&Arc<Waveform>> {
        self.waveform.as_ref()
    }

    pub fn waveform_arrived_at(&self) -> Option<f64> {
        self.waveform_arrived_at.filter(|_| !self.rapid_skip)
    }

    /// Distinguishes consecutive plays of the same song, including gapless repeats.
    pub fn play_id(&self) -> u64 {
        self.play_id
    }

    pub(super) fn set_track(&mut self, track: Option<LibraryTrack>) {
        let changed = self.track.as_ref().map(|t| t.id.as_str())
            != track.as_ref().map(|t| t.id.as_str());
        self.waveform_seek = None;
        self.play_id = self.play_id.wrapping_add(1);
        self.track = track;
        if changed {
            let now = crate::widgets::motion::now();
            self.rapid_skip = self.track.is_some() && skipped_past(self.track_changed_at, now);
            self.track_changed_at = self.track.as_ref().map(|_| now);
        }
    }

    pub(super) fn set_waveform(&mut self, waveform: Option<Arc<Waveform>>) {
        self.waveform_arrived_at = waveform.as_ref().map(|_| crate::widgets::motion::now());
        self.waveform = waveform;
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Whether the track playing is only SoundCloud's 30-second preview of it.
    pub fn is_preview(&self) -> bool {
        self.sc_preview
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
            if self.section.is_none() && section.is_some() {
                crate::telemetry::track(
                    &self.library,
                    "playback_loop_set",
                    Default::default(),
                    cx,
                );
            }
            self.section = section;
            self.sync_gapless_next(cx);
            if self.section.is_some() && self.is_playing() {
                self.wake_poll(cx);
            }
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
        let kind = match timer {
            Some(SleepTimer::EndOfTrack) => "end_of_track",
            Some(SleepTimer::Until(_)) => "minutes",
            None => "off",
        };
        crate::telemetry::track(
            &self.library,
            "sleep_timer_set",
            crate::telemetry::props([("kind", serde_json::Value::from(kind))]),
            cx,
        );
        self.sleep = timer;
        self.sync_gapless_next(cx);
        if self.sleep.is_some() {
            self.wake_poll(cx);
        }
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
        let Some(track) = self.lookup_track(track_id, cx) else {
            return;
        };
        let (keys, queue_source, panel_open, shuffle) = {
            let library = self.library.read(cx);
            let shell = library.shell();
            let shuffle = shell.settings.session.shuffle_enabled;
            let keys = if shuffle {
                library.store().shuffle_keys(&list).unwrap_or_default()
            } else {
                Default::default()
            };
            let queue_source = shell.selected_source.as_ref().map(|selected| {
                let title = if selected.kind == playhead_model::records::SourceType::Soundcloud {
                    selected
                        .id
                        .as_deref()
                        .and_then(|cid| self.integrations.read(cx).soundcloud_collection_title(cid))
                        .map(str::to_string)
                        .unwrap_or_else(|| source::title(shell, selected))
                } else {
                    source::title(shell, selected)
                };
                QueueSource {
                    kind: selected.kind,
                    id: selected.id.clone(),
                    path: selected.path.clone(),
                    title: Some(title),
                }
            });
            (
                keys,
                queue_source,
                shell.settings.session.queue.panel_open,
                shuffle,
            )
        };
        let mut next = queue::build(&list, track_id, queue_source, &keys, shuffle);
        next.panel_open = panel_open;
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| shell.settings.session.queue = next)
        });
        self.load(track, true, cx);
    }

    /// Resolved named-marker playback range for the currently loaded track, if any.
    pub fn active_marker_range(&self, cx: &gpui_kit::App) -> MarkerRange {
        let Some(track) = &self.track else {
            return MarkerRange::default();
        };
        let duration = self.status().duration.max(track.duration);
        self.marker_range_for_duration(&track.id, duration, cx)
    }

    pub(super) fn marker_range_for(&self, track: &LibraryTrack, cx: &gpui_kit::App) -> MarkerRange {
        self.marker_range_for_duration(&track.id, track.duration, cx)
    }

    fn marker_range_for_duration(
        &self,
        track_id: &str,
        duration: f64,
        cx: &gpui_kit::App,
    ) -> MarkerRange {
        let library = self.library.read(cx);
        let shell = library.shell();
        MarkerRange::resolve(
            shell.markers(track_id),
            duration,
            &shell.settings.playback.marker_playback,
        )
    }

    /// Re-evaluates end-marker arming when markers or settings change while a track is loaded.
    fn sync_marker_range(&mut self, cx: &gpui_kit::App) {
        let range = self.active_marker_range(cx);
        if range.end != self.marker_end_seen {
            self.marker_end_seen = range.end;
            self.marker_end_armed = range.should_arm_end(self.status().position);
        }
    }

    /// Loads a track at its remembered position; the queue's active item follows it.
    pub fn load(&mut self, track: LibraryTrack, autoplay: bool, cx: &mut Context<Self>) {
        self.load_at(track, autoplay, LoadStart::Resume, cx);
    }

    fn load_at(
        &mut self,
        track: LibraryTrack,
        autoplay: bool,
        start: LoadStart,
        cx: &mut Context<Self>,
    ) {
        self.remember_position(cx);
        let range = self.marker_range_for(&track, cx);
        let start = match start {
            LoadStart::Fresh => range.initial_position(None),
            LoadStart::Resume => {
                let remember = self.shell(cx).settings.playback.remember_track_positions;
                let saved = remember.then(|| {
                    let saved = self
                        .shell(cx)
                        .settings
                        .session
                        .track_positions
                        .get(&track.id)
                        .copied();
                    positions::resume_position(saved, Some(track.duration))
                });
                range.initial_position(saved)
            }
            LoadStart::Exact(pos) => pos,
        };
        self.marker_end_seen = range.end;
        self.marker_end_armed = range.should_arm_end(start);
        self.error = None;
        self.sc_preview = false;
        self.sc_resolving_autoplay = false;
        self.section = None;
        self.copy_attempted = false;
        if let Some(prev) = self.copy_cancel.take() {
            prev.store(true, Ordering::Relaxed);
        }
        self.sc_resolve_gen = self.sc_resolve_gen.wrapping_add(1);
        self._sc_resolve_task = None;
        self.sc_preloading_id = None;
        self._sc_preload_task = None;
        self._sc_bpm_task = None;

        let source_kind = if track.is_soundcloud() {
            "soundcloud"
        } else if track.is_remote() {
            "network"
        } else {
            "local"
        };
        crate::telemetry::track(
            &self.library,
            "track_loaded",
            crate::telemetry::props([
                ("autoplay", serde_json::Value::Bool(autoplay)),
                ("has_duration", serde_json::Value::Bool(track.duration > 0.0)),
                ("source", serde_json::Value::from(source_kind)),
                (
                    "audio_format",
                    serde_json::Value::String(
                        track
                            .audio_format
                            .clone()
                            .unwrap_or_else(|| "unknown".into()),
                    ),
                ),
            ]),
            cx,
        );

        if track.is_soundcloud() {
            self.player.unload();
            self.load_waveform(&track, cx);
            let gen = self.sc_resolve_gen;
            let id = track.id.clone();
            self.library.update(cx, |library, cx| {
                library.update_session(cx, |shell| {
                    shell.settings.session.active_track_id = Some(id.clone());
                    queue::set_active_track(&mut shell.settings.session.queue, &id);
                })
            });
            self.integrations.update(cx, |integrations, cx| {
                integrations.prefetch_soundcloud_artwork(&track, None, cx);
                integrations.ensure_soundcloud_comments(&track, cx);
            });
            let preloaded = self
                .sc_preloaded
                .take()
                .filter(|(pid, _)| pid == &id)
                .map(|(_, stream)| stream);
            let resolve_task = match preloaded {
                Some(stream) => Task::ready(Ok(stream)),
                None => self
                    .integrations
                    .read(cx)
                    .resolve_soundcloud_stream(&track, cx),
            };
            self.set_track(Some(track.clone()));
            self.sc_resolving_autoplay = autoplay;
            self.player.clear_next();
            self._sc_resolve_task = Some(cx.spawn(async move |this, cx| {
                let result = resolve_task.await;
                let _ = this.update(cx, |this, cx| {
                    if this.sc_resolve_gen != gen {
                        return;
                    }
                    this.sc_resolving_autoplay = false;
                    match result {
                        Ok(resolved) => {
                            let resolved_for_bpm = resolved.clone();
                            let mut playable = track.clone();
                            let headers = match resolved {
                                ResolvedStream::Url {
                                    url,
                                    headers,
                                    preview,
                                } => {
                                    playable.path = url;
                                    this.sc_preview = preview;
                                    headers
                                }
                                ResolvedStream::LocalFile(path) => {
                                    playable.path = path.to_string_lossy().into_owned();
                                    Vec::new()
                                }
                            };
                            if this.cast_airplay {
                                this.airplay_load_track(&playable, headers, start, autoplay, cx);
                            } else if this.cast_device.is_some() {
                                if autoplay {
                                    this.cast_current_track(&playable, start, cx);
                                }
                            } else {
                                this.player
                                    .load_with_headers(&playable, headers, start, autoplay);
                            }
                            // Detect BPM in the background when the track doesn't have one yet.
                            if track.bpm.is_none() {
                                let cancel = Arc::new(AtomicBool::new(false));
                                let duration = track.duration;
                                let bpm_id = track.id.clone();
                                let bpm_task = cx.background_executor().spawn(async move {
                                    playhead_core::soundcloud::analyze_stream_bpm(
                                        &resolved_for_bpm,
                                        duration,
                                        &cancel,
                                    )
                                });
                                this._sc_bpm_task = Some(cx.spawn(async move |this, cx| {
                                    if let Some(bpm) = bpm_task.await {
                                        let _ = this.update(cx, |this, cx| {
                                            if let Some(active) = this
                                                .track
                                                .as_mut()
                                                .filter(|t| t.id == bpm_id && t.bpm.is_none())
                                            {
                                                active.bpm = Some(bpm);
                                                active.bpm_source = Some("analysis".into());
                                            }
                                            this.integrations.update(cx, |int, cx| {
                                                int.set_soundcloud_track_bpm(&bpm_id, bpm, cx);
                                            });
                                            cx.notify();
                                        });
                                    }
                                }));
                            }
                            this.sync_gapless_next(cx);
                            this.wake_poll(cx);
                            cx.notify();
                        }
                        Err(error) => {
                            this.error = Some(format!("SoundCloud playback failed: {error}"));
                            cx.notify();
                        }
                    }
                });
            }));
            cx.emit(PlaybackEvent::TrackChanged(id));
            cx.notify();
            return;
        }

        let headers = self.library.read(cx).auth_headers_for_url(&track.path);
        if self.cast_airplay {
            self.player.unload();
            self.airplay_load_track(&track, headers, start, autoplay, cx);
        } else if self.cast_device.is_some() {
            self.player.unload();
            if autoplay {
                self.cast_current_track(&track, start, cx);
            }
        } else {
            self.player
                .load_with_headers(&track, headers, start, autoplay);
        }
        self.wake_poll(cx);
        let id = track.id.clone();
        let is_external = is_external_track_id(&id);
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| {
                if !is_external {
                    shell.settings.session.active_track_id = Some(id.clone());
                }
                queue::set_active_track(&mut shell.settings.session.queue, &id);
            })
        });
        self.load_waveform(&track, cx);
        self.set_track(Some(track));
        self.sync_gapless_next(cx);
        cx.emit(PlaybackEvent::TrackChanged(id));
        cx.notify();
    }

    /// Pre-queues the next track in `playhead-core` for sample-accurate gapless playback or
    /// crossfade whenever local playback is active without an A/B loop or end-of-track sleep.
    pub(super) fn sync_gapless_next(&mut self, cx: &Context<Self>) {
        let next = self.gapless_candidate(cx);
        self.preload_waveform(next.as_ref(), cx);
        if self.sc_preloading_id.as_deref() != next.as_ref().map(|t| t.id.as_str()) {
            self._sc_preload_task = None;
            self.sc_preloading_id = None;
        }
        let Some(track) = next else {
            self.player.clear_next();
            return;
        };
        if !track.is_soundcloud() {
            self.player.prepare_next(&track);
            return;
        }
        if let Some((_, stream)) = self.sc_preloaded.as_ref().filter(|(id, _)| *id == track.id) {
            if let ResolvedStream::LocalFile(path) = stream {
                let mut playable = track;
                playable.path = path.to_string_lossy().into_owned();
                self.player.prepare_next(&playable);
            } else {
                self.player.clear_next();
            }
            return;
        }
        self.player.clear_next();
        if self.sc_preloading_id.is_some() {
            return;
        }
        let resolve = self
            .integrations
            .read(cx)
            .resolve_soundcloud_stream(&track, cx);
        self.sc_preloading_id = Some(track.id.clone());
        self._sc_preload_task = Some(cx.spawn(async move |this, cx| {
            let result = resolve.await;
            let _ = this.update(cx, |this, cx| {
                this.sc_preloading_id = None;
                if let Ok(stream) = result {
                    this.sc_preloaded = Some((track.id, stream));
                    // Queue only if this is still the right successor after resolution.
                    this.sync_gapless_next(cx);
                }
            });
        }));
    }

    fn gapless_candidate(&self, cx: &Context<Self>) -> Option<LibraryTrack> {
        if self.is_casting()
            || self.section.is_some()
            || self.sleep == Some(SleepTimer::EndOfTrack)
            || (self.marker_end_armed && self.active_marker_range(cx).end.is_some())
        {
            return None;
        }
        let current = self.track.as_ref()?;
        let session = &self.shell(cx).settings.session;
        let next = navigation::on_end(
            &session.queue,
            session.shuffle_enabled,
            session.repeat_mode,
            &[],
            &current.id,
        );
        let next_id = match next {
            NextTrack::QueueItem { track_id, .. } | NextTrack::ListTrack(track_id) => track_id,
            NextTrack::Restart => current.id.clone(),
            NextTrack::Stop => return None,
        };
        let track = self.lookup_track(&next_id, cx)?;
        self.marker_range_for(&track, cx)
            .start
            .is_none()
            .then_some(track)
    }

    /// Lets go of the playing track when it was removed from the library.
    pub fn forget(&mut self, removed: &[String], cx: &mut Context<Self>) {
        let Some(track) = &self.track else { return };
        if !removed.contains(&track.id) {
            return;
        }
        self.player.unload();
        if self.cast_airplay {
            crate::platform::airplay::stop();
            self.cast_playing = false;
            self.cast_status = PlayerStatus::default();
        }
        self.set_track(None);
        self._pending_waveform_task = None;
        self._waveform_task = None;
        if let Some(cancel) = self.waveform_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.sync_gapless_next(cx);
        self.set_waveform(None);
        self.error = None;
        self.sc_preview = false;
        self.sc_resolving_autoplay = false;
        self.section = None;
        self.marker_end_armed = false;
        self.marker_end_seen = None;
        cx.notify();
    }

    pub fn retry(&mut self, cx: &mut Context<Self>) {
        if let Some(track) = self.track.clone() {
            let resume = self.status().position;
            let autoplay = self.player.is_autoplay() || !self.is_playing();
            self.load_at(track, autoplay, LoadStart::Exact(resume), cx);
        }
    }

    pub fn is_playing(&self) -> bool {
        if self.is_casting() {
            self.cast_playing
        } else {
            self.player.status().playing
        }
    }

    /// Whether playback is active or loading a track that will start playing immediately
    /// (`autoplay`). Keeps the menu bar icon and system Now Playing state from flashing to
    /// paused during the brief load between tracks.
    pub fn is_playing_or_loading(&self) -> bool {
        if self.error.is_some() {
            return false;
        }
        if self.is_casting() {
            self.cast_playing
        } else {
            let status = self.player.status();
            status.playing
                || (status.loading && self.player.is_autoplay())
                || self.sc_resolving_autoplay
        }
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.track.is_none() {
            return;
        }
        self.sc_resolving_autoplay = false;
        if self.is_casting() {
            self.cast_toggle(cx);
            self.remember_position(cx);
            return;
        }
        self.player.toggle();
        self.wake_poll(cx);
        self.remember_position(cx);
        cx.notify();
    }

    /// While the output ring restarts, a callback may still report the old position, or
    /// the new position with zero rate. Neither should interrupt the native sweep (#84).
    pub fn waveform_playback(&self) -> (f64, f64) {
        let live = self.live_playback();
        if let Some(seek) = &self.waveform_seek {
            if !self.is_casting() {
                return seek.clock(self.status(), live, seek.at.elapsed());
            }
        }
        live
    }

    /// Seeks to a fraction of the track.
    pub fn seek_fraction(&mut self, fraction: f64, cx: &mut Context<Self>) {
        let duration = self
            .status()
            .duration
            .max(self.track.as_ref().map_or(0.0, |t| t.duration));
        if duration > 0.0 {
            let target = fraction.clamp(0.0, 1.0) * duration;
            self.seek_target(target, cx);
        }
    }

    /// Seeks to `seconds` (Now Playing's scrubber).
    pub fn seek_to(&mut self, seconds: f64, cx: &mut Context<Self>) {
        if self.track.is_some() {
            let target = seconds.max(0.0);
            self.seek_target(target, cx);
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
        self.seek_target((self.status().position + seconds).max(0.0), cx);
    }

    fn seek_target(&mut self, target: f64, cx: &mut Context<Self>) {
        let range = self.active_marker_range(cx);
        self.marker_end_seen = range.end;
        self.marker_end_armed = range.should_arm_end(target);
        if self.is_casting() {
            self.cast_seek(target, cx);
        } else {
            self.player.seek(target);
            if crate::window::native_layers::SUPPORTED {
                self.waveform_seek = Some(WaveformSeek {
                    at: Instant::now(),
                    target: self.player.status().position,
                    // Match the effective tempo without cloning all DSP settings.
                    rate: if self.equalizer_tool {
                        self.shell(cx).settings.playback.playback_rate.clamp(0.5, 2.0)
                    } else {
                        1.0
                    },
                });
            }
            self.sync_gapless_next(cx);
        }
        self.wake_poll(cx);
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
                self.play_id = self.play_id.wrapping_add(1);
                let range = self.active_marker_range(cx);
                let at = range.restart_position();
                self.marker_end_seen = range.end;
                self.marker_end_armed = range.should_arm_end(at);
                if self.is_casting() {
                    self.cast_seek(at, cx);
                    if !self.cast_playing {
                        self.cast_toggle(cx);
                    }
                } else {
                    self.player.seek(at);
                    self.player.play();
                    self.sync_gapless_next(cx);
                }
                self.wake_poll(cx);
                return;
            }
            NextTrack::Stop => {
                self.play_id = self.play_id.wrapping_add(1);
                let range = self.active_marker_range(cx);
                let at = range.restart_position();
                self.marker_end_seen = range.end;
                self.marker_end_armed = range.should_arm_end(at);
                if self.is_casting() {
                    if self.cast_playing {
                        self.cast_toggle(cx);
                    }
                    self.cast_seek(at, cx);
                } else {
                    self.player.pause();
                    self.player.seek(at);
                    self.sync_gapless_next(cx);
                }
                self.wake_poll(cx);
                cx.notify();
                return;
            }
        };
        if let Some(track) = self.lookup_track(&track_id, cx) {
            self.load_at(track, autoplay, LoadStart::Fresh, cx);
        }
    }

    /// Removes any saved resume position for `track_id` (e.g. when playback reaches the end).
    pub(super) fn clear_position(&mut self, track_id: &str, cx: &mut Context<Self>) {
        if !self
            .shell(cx)
            .settings
            .session
            .track_positions
            .contains_key(track_id)
        {
            return;
        }
        let id = track_id.to_string();
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| {
                shell.settings.session.track_positions.remove(&id);
            })
        });
    }

    /// Saves where the playing track is, when remembering positions is on (also on quit).
    pub fn remember_position(&mut self, cx: &mut Context<Self>) {
        let Some(track) = &self.track else { return };
        if is_external_track_id(&track.id)
            || !self.shell(cx).settings.playback.remember_track_positions
        {
            return;
        }
        let status = self.status();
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

struct WaveformSeek {
    at: Instant,
    target: f64,
    rate: f64,
}

impl WaveformSeek {
    // Only bridge the output restart. No timer or extra redraw is scheduled.
    const GRACE: Duration = Duration::from_millis(100);

    fn clock(&self, status: &PlayerStatus, live: (f64, f64), elapsed: Duration) -> (f64, f64) {
        if elapsed >= Self::GRACE {
            return live;
        }
        if !status.playing || status.loading || status.buffering {
            return (self.target, 0.0);
        }
        let furthest = self.target + Self::GRACE.as_secs_f64() * live.1;
        if live.1 > 0.0 && (self.target..=furthest).contains(&live.0) {
            live
        } else {
            (self.target, self.rate)
        }
    }
}

#[cfg(test)]
mod waveform_tests {
    use super::*;

    #[test]
    fn only_quick_skips_go_without_the_entrance() {
        assert!(!skipped_past(None, 10.0));
        assert!(skipped_past(Some(10.0), 10.2));
        // Next, at an easy pace: the last waveform is still drawing in, and so is this one.
        assert!(!skipped_past(Some(10.0), 10.5));
        assert!(!skipped_past(Some(10.0), 12.0));
    }

    #[test]
    fn seek_bridges_zero_rate_and_stale_callbacks_only_until_audio_catches_up() {
        let seek = WaveformSeek {
            at: Instant::now(),
            target: 42.0,
            rate: 1.5,
        };
        let status = PlayerStatus {
            playing: true,
            ..Default::default()
        };
        let early = Duration::from_millis(15);
        for sample in [(42.0, 0.0), (5.0, 1.5), (95.0, 1.5)] {
            assert_eq!(seek.clock(&status, sample, early), (42.0, 1.5));
        }
        let resumed = (42.01, 1.0);
        assert_eq!(seek.clock(&status, resumed, early), resumed);
        let stalled = (42.05, 0.0);
        assert_eq!(seek.clock(&status, stalled, WaveformSeek::GRACE), stalled);
    }

    #[test]
    fn seek_does_not_animate_paused_loading_or_buffering_audio() {
        let seek = WaveformSeek {
            at: Instant::now(),
            target: 42.0,
            rate: 1.0,
        };
        for (playing, loading, buffering) in [
            (false, false, false),
            (true, true, false),
            (true, false, true),
        ] {
            let status = PlayerStatus {
                playing,
                loading,
                buffering,
                ..Default::default()
            };
            assert_eq!(
                seek.clock(&status, (12.0, 1.0), Duration::ZERO),
                (42.0, 0.0)
            );
        }
    }
}
