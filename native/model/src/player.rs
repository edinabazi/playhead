//! Drives the core playback engine for one track at a time.
//!
//! The view polls [`Player::poll`] once per frame; it returns what changed so the view can move
//! to the next track or show an error. All decisions about *which* track plays live in
//! [`crate::navigation`].

use std::path::PathBuf;

use playhead_core::playback::{
    AudiophileConfig, DspSettings, PlaybackEngine, PlaybackEvent, SignalPath,
};

use crate::audio::{equalizer, volume};
use crate::records::LibraryTrack;
use crate::settings::PlaybackSettings;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerStatus {
    pub track_id: Option<String>,
    pub playing: bool,
    pub loading: bool,
    pub buffering: bool,
    pub position: f64,
    pub duration: f64,
    pub peak_left: f32,
    pub peak_right: f32,
    pub limiter_reduction_db: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerEvent {
    Loaded {
        track_id: String,
        duration: f64,
    },
    Ended {
        track_id: String,
    },
    /// Seamless gapless or crossfade transition into the pre-queued track.
    Transitioned {
        track_id: String,
        duration: f64,
    },
    Failed {
        track_id: String,
        message: String,
    },
    /// No audio output could be opened.
    OutputFailed(String),
    /// Playback paused automatically because headphones or an external DAC disconnected.
    OutputDisconnected(String),
}

pub struct Player {
    engine: Option<PlaybackEngine>,
    /// Monotonic token sequence so pre-queued next tracks never overwrite the active `token`.
    token_seq: u64,
    token: u64,
    track_id: Option<String>,
    /// Pre-queued `(token, track_id)` for gapless / crossfade transition.
    next_queued: Option<(u64, String)>,
    autoplay: bool,
    loading: bool,
    base_volume: f64,
    muted: bool,
    normalization_gain: f64,
    status: PlayerStatus,
}

impl Player {
    /// A player; without an engine (no audio device) every command does nothing.
    pub fn new() -> Self {
        let engine = PlaybackEngine::new().ok();
        Self {
            engine,
            token_seq: 0,
            token: 0,
            track_id: None,
            next_queued: None,
            autoplay: false,
            loading: false,
            base_volume: 1.0,
            muted: false,
            normalization_gain: 1.0,
            status: PlayerStatus::default(),
        }
    }

    pub fn is_available(&self) -> bool {
        self.engine.is_some()
    }

    pub fn track_id(&self) -> Option<&str> {
        self.track_id.as_deref()
    }

    pub fn volume(&self) -> f64 {
        self.base_volume
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn set_output_device(&mut self, name: Option<String>) {
        if let Some(engine) = &self.engine {
            engine.set_output_device(name);
        }
    }

    pub fn set_crossfade(&self, seconds: f64) {
        if let Some(engine) = &self.engine {
            engine.set_crossfade(seconds);
        }
    }

    pub fn set_audiophile_config(&self, settings: &PlaybackSettings) {
        if let Some(engine) = &self.engine {
            engine.set_audiophile_config(AudiophileConfig {
                exclusive_mode: settings.exclusive_mode,
                auto_sample_rate: settings.auto_sample_rate,
                memory_play: settings.memory_play,
                resampler_quality: settings.resampler_quality,
                dop: settings.dop_output,
            });
            engine.set_auto_pause_on_disconnect(settings.auto_pause_on_disconnect);
        }
    }

    pub fn signal_path(&self) -> SignalPath {
        self.engine
            .as_ref()
            .map(PlaybackEngine::signal_path)
            .unwrap_or_default()
    }

    pub fn normalization_active(&self) -> bool {
        (self.normalization_gain - 1.0).abs() > 1e-4
    }

    fn alloc_token(&mut self) -> u64 {
        self.token_seq += 1;
        self.token_seq
    }

    /// Pre-opens the next local track for sample-accurate gapless playback or crossfade.
    pub fn prepare_next(&mut self, track: &LibraryTrack) {
        if playhead_core::stream::is_http_url(&track.path) {
            self.clear_next();
            return;
        }
        if self
            .next_queued
            .as_ref()
            .is_some_and(|(_, id)| id == &track.id)
        {
            return;
        }
        let resolved = if crate::network::smb::is_smb_url(&track.path) {
            match crate::network::smb::resolve_mounted_path(&track.path) {
                Some(path) => path,
                None => {
                    self.clear_next();
                    return;
                }
            }
        } else {
            PathBuf::from(&track.path)
        };
        let next_token = self.alloc_token();
        self.next_queued = Some((next_token, track.id.clone()));
        if let Some(engine) = &self.engine {
            let fallback = (track.duration > 0.0).then_some(track.duration);
            engine.queue_next_cue(resolved, next_token, fallback, track.cue_start, track.cue_end);
        }
    }

    pub fn clear_next(&mut self) {
        if self.next_queued.take().is_some() {
            if let Some(engine) = &self.engine {
                engine.clear_next();
            }
        }
    }

    /// Loads `track` at `start` seconds and plays it once loaded when `autoplay` is set.
    pub fn load(&mut self, track: &LibraryTrack, start: f64, autoplay: bool) {
        self.load_with_headers(track, Vec::new(), start, autoplay);
    }

    /// Loads `track` with optional HTTP headers (e.g., Basic Auth for WebDAV) or SMB mount
    /// resolution.
    pub fn load_with_headers(
        &mut self,
        track: &LibraryTrack,
        headers: Vec<(String, String)>,
        start: f64,
        autoplay: bool,
    ) {
        self.token = self.alloc_token();
        self.track_id = Some(track.id.clone());
        self.next_queued = None;
        self.autoplay = autoplay;
        self.loading = true;
        self.status = PlayerStatus {
            track_id: Some(track.id.clone()),
            position: start,
            duration: track.duration,
            loading: true,
            ..Default::default()
        };
        if let Some(engine) = &self.engine {
            let fallback = (track.duration > 0.0).then_some(track.duration);
            if playhead_core::stream::is_http_url(&track.path) {
                let ext = track
                    .audio_format
                    .as_deref()
                    .map(|f| f.to_ascii_lowercase())
                    .filter(|f| f != "stream" && !f.contains('/'));
                engine.load_url(
                    track.path.clone(),
                    headers,
                    ext,
                    self.token,
                    start.max(0.0),
                    fallback,
                );
            } else {
                let resolved = if crate::network::smb::is_smb_url(&track.path) {
                    crate::network::smb::resolve_mounted_path(&track.path)
                        .unwrap_or_else(|| PathBuf::from(&track.path))
                } else {
                    PathBuf::from(&track.path)
                };
                engine.load_cue(
                    resolved,
                    self.token,
                    start.max(0.0),
                    fallback,
                    track.cue_start,
                    track.cue_end,
                );
            }
            if autoplay {
                engine.play();
            }
        }
    }

    /// Reloads `track` from a staged temporary local copy (mounted network drive recovery).
    pub fn load_staged_copy(
        &mut self,
        track: &LibraryTrack,
        staged_path: PathBuf,
        start: f64,
        autoplay: bool,
    ) {
        self.token = self.alloc_token();
        self.track_id = Some(track.id.clone());
        self.next_queued = None;
        self.autoplay = autoplay;
        self.loading = true;
        self.status = PlayerStatus {
            track_id: Some(track.id.clone()),
            position: start,
            duration: track.duration,
            loading: true,
            ..Default::default()
        };
        if let Some(engine) = &self.engine {
            let fallback = (track.duration > 0.0).then_some(track.duration);
            engine.load_cue(
                staged_path,
                self.token,
                start.max(0.0),
                fallback,
                track.cue_start,
                track.cue_end,
            );
            if autoplay {
                engine.play();
            }
        }
    }

    pub fn is_autoplay(&self) -> bool {
        self.autoplay
    }

    pub fn unload(&mut self) {
        self.track_id = None;
        self.next_queued = None;
        self.loading = false;
        self.status = PlayerStatus::default();
        if let Some(engine) = &self.engine {
            engine.unload();
        }
    }

    pub fn play(&mut self) {
        self.autoplay = true;
        if let Some(engine) = &self.engine {
            engine.play();
        }
    }

    pub fn pause(&mut self) {
        self.autoplay = false;
        if let Some(engine) = &self.engine {
            engine.pause();
        }
    }

    pub fn toggle(&mut self) {
        if self.status.playing || (self.loading && self.autoplay) {
            self.pause();
        } else {
            self.play();
        }
    }

    pub fn seek(&mut self, seconds: f64) {
        let duration = self.status.duration;
        let target = if duration > 0.0 {
            seconds.clamp(0.0, duration)
        } else {
            seconds.max(0.0)
        };
        self.status.position = target;
        self.next_queued = None;
        if let Some(engine) = &self.engine {
            engine.seek(target);
        }
    }

    pub fn set_rate(&self, rate: f64, preserve_pitch: bool) {
        if let Some(engine) = &self.engine {
            engine.set_rate(rate.clamp(0.5, 2.0), preserve_pitch);
        }
    }

    pub fn set_volume(&mut self, volume: f64, settings: &PlaybackSettings) {
        self.base_volume = volume::clamp_base(volume, settings.volume_boost_enabled);
        self.apply_dsp(settings);
    }

    pub fn set_muted(&mut self, muted: bool, settings: &PlaybackSettings) {
        self.muted = muted;
        self.apply_dsp(settings);
    }

    pub fn set_normalization_gain(&mut self, gain: f64, settings: &PlaybackSettings) {
        self.normalization_gain = gain;
        self.apply_dsp(settings);
    }

    /// Sends volume, boost, parametric equalizer, and crossfeed settings to the engine.
    pub fn apply_dsp(&self, settings: &PlaybackSettings) {
        let Some(engine) = &self.engine else {
            return;
        };
        let boost = settings.volume_boost_enabled;
        let (element, boost_gain) =
            volume::output(self.base_volume, self.normalization_gain, boost);
        let (_, gains_db) = equalizer::active_gains(&settings.equalizer);
        let (preamp_db, parametric_bands) = equalizer::active_parametric(&settings.equalizer);
        engine.set_dsp(DspSettings {
            processing_enabled: settings.equalizer.enabled
                || settings.crossfeed_enabled
                || boost
                || boost_gain > 1.0,
            preamp_db,
            gains_db,
            parametric_bands,
            crossfeed_enabled: settings.crossfeed_enabled,
            boost_gain,
            volume: element,
            muted: self.muted,
        });
    }

    pub fn status(&self) -> &PlayerStatus {
        &self.status
    }

    /// Registers a wakeup callback fired whenever the engine queues an event for `poll()`.
    pub fn set_event_waker(&self, waker: Option<playhead_core::playback::EventWaker>) {
        if let Some(engine) = &self.engine {
            engine.set_event_waker(waker);
        }
    }

    /// Current heard position extrapolated to now without waiting for the next `poll()`.
    pub fn live_position(&self) -> f64 {
        self.live_playback().0
    }

    /// Current heard `(position, advancing_rate)` extrapolated to now without consuming meter peaks.
    pub fn live_playback(&self) -> (f64, f64) {
        if self.loading || self.token == 0 {
            return (self.status.position, 0.0);
        }
        if let Some(engine) = &self.engine {
            let (token, position, advancing) = engine.live_playback();
            if token == self.token {
                return (position, advancing);
            }
        }
        (self.status.position, 0.0)
    }

    /// Atomically reads and resets `(peak_left, peak_right, limiter_reduction_db)` directly from
    /// the audio engine for open level meters.
    pub fn take_peaks(&self) -> (f32, f32, f32) {
        self.engine
            .as_ref()
            .map(PlaybackEngine::take_peaks)
            .unwrap_or((0.0, 0.0, 0.0))
    }

    /// Reads the engine's status and events; call once per frame.
    pub fn poll(&mut self) -> Vec<PlayerEvent> {
        let Some(engine) = &self.engine else {
            return Vec::new();
        };
        let mut events = Vec::new();
        for event in engine.take_events() {
            match event {
                PlaybackEvent::Loaded {
                    token, duration, ..
                } if token == self.token => {
                    self.loading = false;
                    self.status.duration = duration;
                    events.push(PlayerEvent::Loaded {
                        track_id: self.track_id.clone().unwrap_or_default(),
                        duration,
                    });
                }
                PlaybackEvent::DurationChange { token, duration } if token == self.token => {
                    self.status.duration = duration;
                }
                PlaybackEvent::Ended { token, .. } if token == self.token => {
                    events.push(PlayerEvent::Ended {
                        track_id: self.track_id.clone().unwrap_or_default(),
                    });
                }
                PlaybackEvent::Transitioned { token, duration }
                    if self
                        .next_queued
                        .as_ref()
                        .is_some_and(|(next_tok, _)| *next_tok == token) =>
                {
                    if let Some((_, next_id)) = self.next_queued.take() {
                        self.token = token;
                        self.track_id = Some(next_id.clone());
                        self.loading = false;
                        self.status.track_id = Some(next_id.clone());
                        self.status.duration = duration;
                        self.status.position = 0.0;
                        events.push(PlayerEvent::Transitioned {
                            track_id: next_id,
                            duration,
                        });
                    }
                }
                PlaybackEvent::LoadFailed { token, message, .. }
                | PlaybackEvent::Error { token, message, .. }
                    if token == self.token =>
                {
                    self.loading = false;
                    events.push(PlayerEvent::Failed {
                        track_id: self.track_id.clone().unwrap_or_default(),
                        message,
                    });
                }
                PlaybackEvent::OutputFailed { message } => {
                    events.push(PlayerEvent::OutputFailed(message))
                }
                PlaybackEvent::OutputDisconnected { device } => {
                    self.autoplay = false;
                    events.push(PlayerEvent::OutputDisconnected(device));
                }
                _ => {}
            }
        }
        let status = engine.status();
        if status.token == self.token && self.token != 0 {
            self.status.playing = status.playing;
            self.status.buffering = status.buffering;
            if !self.loading {
                self.status.position = status.position;
            }
            if status.duration > 0.0 {
                self.status.duration = status.duration;
            }
            self.status.peak_left = status.peak_left;
            self.status.peak_right = status.peak_right;
            self.status.limiter_reduction_db = status.limiter_reduction_db;
        }
        self.status.loading = self.loading;
        self.status.track_id = self.track_id.clone();
        events
    }
}

impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}
