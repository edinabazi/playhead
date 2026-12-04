//! Drives the core playback engine for one track at a time.
//!
//! The view polls [`Player::poll`] once per frame; it returns what changed so the view can move
//! to the next track or show an error. All decisions about *which* track plays live in
//! [`crate::navigation`].

use std::path::PathBuf;

use playhead_core::playback::{DspSettings, PlaybackEngine, PlaybackEvent};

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
    Failed {
        track_id: String,
        message: String,
    },
    /// No audio output could be opened.
    OutputFailed(String),
}

pub struct Player {
    engine: Option<PlaybackEngine>,
    token: u64,
    track_id: Option<String>,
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
            token: 0,
            track_id: None,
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
        self.token += 1;
        self.track_id = Some(track.id.clone());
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
                engine.load(resolved, self.token, start.max(0.0), fallback);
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
        self.token += 1;
        self.track_id = Some(track.id.clone());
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
            engine.load(staged_path, self.token, start.max(0.0), fallback);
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

    /// Sends volume, boost and equalizer settings to the engine.
    pub fn apply_dsp(&self, settings: &PlaybackSettings) {
        let Some(engine) = &self.engine else {
            return;
        };
        let boost = settings.volume_boost_enabled;
        let (element, boost_gain) =
            volume::output(self.base_volume, self.normalization_gain, boost);
        let (preamp_db, gains_db) = equalizer::active_gains(&settings.equalizer);
        engine.set_dsp(DspSettings {
            processing_enabled: settings.equalizer.enabled || boost,
            preamp_db,
            gains_db,
            boost_gain,
            volume: element,
            muted: self.muted,
        });
    }

    pub fn status(&self) -> &PlayerStatus {
        &self.status
    }

    /// Reads the engine's status and events; call once per frame.
    pub fn poll(&mut self) -> Vec<PlayerEvent> {
        let Some(engine) = &self.engine else {
            return Vec::new();
        };
        let mut events = Vec::new();
        let track_id = self.track_id.clone().unwrap_or_default();
        for event in engine.take_events() {
            match event {
                PlaybackEvent::Loaded {
                    token, duration, ..
                } if token == self.token => {
                    self.loading = false;
                    self.status.duration = duration;
                    events.push(PlayerEvent::Loaded {
                        track_id: track_id.clone(),
                        duration,
                    });
                }
                PlaybackEvent::DurationChange { token, duration } if token == self.token => {
                    self.status.duration = duration;
                }
                PlaybackEvent::Ended { token, .. } if token == self.token => {
                    events.push(PlayerEvent::Ended {
                        track_id: track_id.clone(),
                    });
                }
                PlaybackEvent::LoadFailed { token, message, .. }
                | PlaybackEvent::Error { token, message, .. }
                    if token == self.token =>
                {
                    self.loading = false;
                    events.push(PlayerEvent::Failed {
                        track_id: track_id.clone(),
                        message,
                    });
                }
                PlaybackEvent::OutputFailed { message } => {
                    events.push(PlayerEvent::OutputFailed(message))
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
