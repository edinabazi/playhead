//! Native playback for local files. A worker thread decodes and resamples into a lock-free ring
//! buffer; the cpal callback runs the same chain as the renderer's Web Audio graph (volume →
//! preamp → 10-band peaking EQ → boost → limiter → -1 dBFS ceiling) so settings take effect
//! immediately. The Electron side drives it like a media element: load, play, pause, seek, rate.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use parking_lot::{Condvar, Mutex};
use serde::Serialize;
use signalsmith_stretch::Stretch;

mod chain;
mod dop;
#[cfg(test)]
mod gapless_tests;
mod signal_path;
#[cfg(target_os = "windows")]
mod wasapi_exclusive;
#[cfg(any(target_os = "windows", test))]
mod wasapi_format;

use chain::DspChain;
use dop::DopStamp;
pub use signal_path::{SignalPath, SignalQuality};
use crate::coreaudio_hal::{self, HalStatus, HogGuard};
use crate::decode::AudioFile;
use crate::dsp::{ParametricBand, TpdfDither};
use crate::error::{CoreError, Result};
use crate::resample::{ResamplerQuality, StreamResampler};

pub const EQ_FREQUENCIES: [f64; 10] =
    [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
pub const EQ_Q: f64 = 1.41;
pub const MAX_PARAMETRIC_BANDS: usize = 32;
pub const MIN_RATE: f64 = 0.25;
pub const MAX_RATE: f64 = 4.0;
/// Cap for Memory Play RAM buffering (512 MiB) to protect against multi-GB recordings.
const MAX_MEMORY_PLAY_BYTES: u64 = 512 * 1024 * 1024;

/// Everything between the decoder and the device is stereo; the device mapping happens last.
const CHANNELS: usize = 2;
const RING_SECONDS: f64 = 2.0;
/// Minimum free frames in the 2-second ring before the worker wakes to decode another batch.
/// At 48 kHz, 8192 frames is ~170 ms (still leaving >1.8 s buffered), cutting worker wakeups ~15x.
const REFILL_FRAMES: usize = 8192;
/// Leave enough time to flush the final filter tail if no successor is queued.
const END_LEAD_SECONDS: f64 = 0.10;
const MARKER_CAPACITY: usize = 1024;
const GAIN_SMOOTHING_SECONDS: f64 = 0.015;
const TRANSPORT_FADE_SECONDS: f64 = 0.005;
const IDLE_STREAM_TIMEOUT: Duration = Duration::from_secs(10);
const DEVICE_POLL_INTERVAL: Duration = Duration::from_secs(1);
const OUTPUT_RETRY_INTERVAL: Duration = Duration::from_secs(2);
/// Most a status read extrapolates past the last audio callback.
const MAX_EXTRAPOLATION_SECONDS: f64 = 0.25;

#[derive(Clone, Debug, PartialEq)]
pub struct DspSettings {
    /// False bypasses every effect (EQ, crossfeed, boost, limiter, ceiling).
    pub processing_enabled: bool,
    pub preamp_db: f64,
    /// Legacy 10-band graphic EQ gains (used when `parametric_bands` is empty, e.g. `playhead-node`).
    pub gains_db: [f64; 10],
    /// Parametric EQ bands (Peaking, LowShelf, HighShelf, LowPass, HighPass; up to 32).
    pub parametric_bands: Vec<ParametricBand>,
    /// Bauer stereophonic-to-binaural (BS2B) headphone crossfeed.
    pub crossfeed_enabled: bool,
    /// Linear gain above 100% volume, applied inside the processing chain.
    pub boost_gain: f64,
    /// Media element volume, 0..=1.
    pub volume: f64,
    pub muted: bool,
}

impl Default for DspSettings {
    fn default() -> Self {
        Self {
            processing_enabled: false,
            preamp_db: 0.0,
            gains_db: [0.0; 10],
            parametric_bands: Vec::new(),
            crossfeed_enabled: false,
            boost_gain: 1.0,
            volume: 1.0,
            muted: false,
        }
    }
}

/// Engine-level audiophile configuration (CoreAudio HAL, Memory Play, Resampler precision).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudiophileConfig {
    /// Claim macOS CoreAudio Exclusive / Hog mode on the output DAC while playing.
    pub exclusive_mode: bool,
    /// Automatically switch DAC hardware sample rate to match each loaded track.
    pub auto_sample_rate: bool,
    /// Reads local files into RAM before decoding, so a slow disk or NAS can't cause dropouts.
    pub memory_play: bool,
    /// Resampler filter precision when conversion is required.
    pub resampler_quality: ResamplerQuality,
    /// Send DSD files to the DAC as DoP (DSD over PCM) when exclusive mode allows it.
    pub dop: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PlaybackEvent {
    #[serde(rename_all = "camelCase")]
    Loaded { token: u64, duration: f64, sample_rate: u32, channels: usize },
    #[serde(rename_all = "camelCase")]
    LoadFailed { token: u64, code: String, message: String },
    #[serde(rename_all = "camelCase")]
    Seeked { token: u64, position: f64 },
    #[serde(rename_all = "camelCase")]
    DurationChange { token: u64, duration: f64 },
    #[serde(rename_all = "camelCase")]
    Ended { token: u64, position: f64 },
    /// Seamless gapless or crossfade handoff to a pre-queued next track.
    #[serde(rename_all = "camelCase")]
    Transitioned { token: u64, duration: f64 },
    #[serde(rename_all = "camelCase")]
    Error { token: u64, code: String, message: String },
    #[serde(rename_all = "camelCase")]
    Output { device: String, sample_rate: u32, channels: u16 },
    #[serde(rename_all = "camelCase")]
    OutputDisconnected { device: String },
    #[serde(rename_all = "camelCase")]
    OutputFailed { message: String },
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackStatus {
    /// Token of the loaded track, 0 when nothing is loaded.
    pub token: u64,
    pub playing: bool,
    /// Heard position in seconds (output latency removed), extrapolated to now.
    pub position: f64,
    pub duration: f64,
    /// Media seconds per wall-clock second right now: 0 while paused or waiting for data.
    pub advancing: f64,
    pub buffering: bool,
    pub ended: bool,
    /// Highest absolute output sample per channel since the previous status read.
    pub peak_left: f32,
    pub peak_right: f32,
    /// Deepest limiter gain reduction (negative dB) since the previous status read.
    pub limiter_reduction_db: f32,
    pub sample_rate: u32,
}

pub type EventSink = Arc<dyn Fn(PlaybackEvent) + Send + Sync>;
pub type EventWaker = Arc<dyn Fn() + Send + Sync>;

/// Zero-spin command queue for the playback worker thread.
///
/// Unlike `crossbeam_channel::Receiver::recv_timeout`, which runs a spin + `yield_now` backoff
/// loop on every timeout cycle, a mutex + condvar parks immediately in the kernel with ~0% idle
/// CPU while waking instantaneously when a command arrives.
struct CommandQueue {
    state: Mutex<(VecDeque<Command>, bool)>,
    wake: Condvar,
}

enum RecvResult {
    Command(Command),
    Timeout,
    Disconnected,
}

impl CommandQueue {
    fn new() -> Self {
        Self {
            state: Mutex::new((VecDeque::new(), false)),
            wake: Condvar::new(),
        }
    }

    fn send(&self, command: Command) {
        let mut state = self.state.lock();
        if !state.1 {
            state.0.push_back(command);
            self.wake.notify_one();
        }
    }

    fn close(&self) {
        let mut state = self.state.lock();
        state.1 = true;
        self.wake.notify_one();
    }

    fn try_recv(&self) -> RecvResult {
        let mut state = self.state.lock();
        if let Some(cmd) = state.0.pop_front() {
            RecvResult::Command(cmd)
        } else if state.1 {
            RecvResult::Disconnected
        } else {
            RecvResult::Timeout
        }
    }

    fn recv(&self) -> Option<Command> {
        let mut state = self.state.lock();
        loop {
            if let Some(cmd) = state.0.pop_front() {
                return Some(cmd);
            }
            if state.1 {
                return None;
            }
            self.wake.wait(&mut state);
        }
    }

    fn recv_timeout(&self, timeout: Duration) -> RecvResult {
        let mut state = self.state.lock();
        if let Some(cmd) = state.0.pop_front() {
            return RecvResult::Command(cmd);
        }
        if state.1 {
            return RecvResult::Disconnected;
        }
        let _ = self.wake.wait_for(&mut state, timeout);
        if let Some(cmd) = state.0.pop_front() {
            RecvResult::Command(cmd)
        } else if state.1 {
            RecvResult::Disconnected
        } else {
            RecvResult::Timeout
        }
    }
}

enum Command {
    Load {
        path: PathBuf,
        token: u64,
        position: f64,
        fallback_duration: Option<f64>,
        cue_start: Option<f64>,
        cue_end: Option<f64>,
    },
    LoadUrl {
        url: String,
        headers: Vec<(String, String)>,
        extension: Option<String>,
        token: u64,
        position: f64,
        fallback_duration: Option<f64>,
    },
    Play,
    Pause,
    Seek(f64),
    SetRate { rate: f64, preserve_pitch: bool },
    SetOutputDevice(Option<String>),
    SetAudiophileConfig(AudiophileConfig),
    SetAutoPauseOnDisconnect(bool),
    QueueNext {
        path: PathBuf,
        token: u64,
        fallback_duration: Option<f64>,
        cue_start: Option<f64>,
        cue_end: Option<f64>,
    },
    ClearNext,
    SetCrossfade(f64),
    Unload,
    Shutdown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputDeviceInfo {
    pub name: String,
    pub is_default: bool,
}

/// Lists available local audio output devices (`cpal`), marking the current system default.
pub fn list_output_devices() -> Vec<OutputDeviceInfo> {
    let host = cpal::default_host();
    let default_id = host.default_output_device().and_then(|d| d.id().ok());
    let Ok(devices) = host.output_devices() else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for device in devices {
        let Ok(desc) = device.description() else {
            continue;
        };
        let name = desc.name().to_string();
        if name.is_empty() || !seen.insert(name.clone()) {
            continue;
        }
        let is_default = default_id.is_some() && device.id().ok() == default_id;
        out.push(OutputDeviceInfo { name, is_default });
    }
    out
}

/// Where a run of ring frames sits in the source. Only pushed when the mapping changes (load,
/// seek, rate change) and at the end of the file, so the ring needs very few.
#[derive(Clone, Copy, Debug)]
struct Marker {
    frame: u64,
    source_seconds: f64,
    seconds_per_frame: f64,
    end: bool,
    /// Seamless transition to a pre-queued next track `(token, duration)`.
    transition: Option<(u64, f64)>,
}

struct Shared {
    epoch: Instant,
    playing: AtomicBool,
    /// Bumped on every seek/load; the callback then drops ring frames before `flush_before`.
    generation: AtomicU64,
    flush_before: AtomicU64,
    dsp: Mutex<DspSettings>,
    /// Settings waiting for the callback to pick up, and the ones it replaced, which the
    /// engine drops so the audio thread never allocates or frees.
    dsp_pending: Mutex<Option<DspSettings>>,
    dsp_retired: Mutex<Option<DspSettings>>,
    /// Token of a gapless/crossfade handoff the callback reached, for the engine to announce.
    transition_pending: AtomicU64,

    heard_bits: AtomicU64,
    consumed_bits: AtomicU64,
    position_nanos: AtomicU64,
    advancing_bits: AtomicU64,
    peak_left: AtomicU32,
    peak_right: AtomicU32,
    /// Positive dB of gain reduction; positive f32 bit patterns order like the values.
    reduction: AtomicU32,
    ended: AtomicBool,
    starved: AtomicBool,
    stream_failed: AtomicBool,

    token: AtomicU64,
    duration_bits: AtomicU64,
    sample_rate: AtomicU32,
    track_ended: AtomicBool,

    events: Mutex<Vec<PlaybackEvent>>,
    sink: Mutex<Option<EventSink>>,
    waker: Mutex<Option<EventWaker>>,
    signal_path: Mutex<SignalPath>,
}

impl Shared {
    fn new() -> Self {
        Self {
            epoch: Instant::now(),
            playing: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            flush_before: AtomicU64::new(0),
            dsp: Mutex::new(DspSettings::default()),
            dsp_pending: Mutex::new(None),
            dsp_retired: Mutex::new(None),
            transition_pending: AtomicU64::new(0),
            heard_bits: AtomicU64::new(0f64.to_bits()),
            consumed_bits: AtomicU64::new(0f64.to_bits()),
            position_nanos: AtomicU64::new(0),
            advancing_bits: AtomicU64::new(0f64.to_bits()),
            peak_left: AtomicU32::new(0),
            peak_right: AtomicU32::new(0),
            reduction: AtomicU32::new(0),
            ended: AtomicBool::new(false),
            starved: AtomicBool::new(false),
            stream_failed: AtomicBool::new(false),
            token: AtomicU64::new(0),
            duration_bits: AtomicU64::new(0f64.to_bits()),
            sample_rate: AtomicU32::new(0),
            track_ended: AtomicBool::new(false),
            events: Mutex::new(Vec::new()),
            sink: Mutex::new(None),
            waker: Mutex::new(None),
            signal_path: Mutex::new(SignalPath::default()),
        }
    }

    fn now_nanos(&self) -> u64 {
        self.epoch.elapsed().as_nanos() as u64
    }

    fn emit(&self, event: PlaybackEvent) {
        let sink = self.sink.lock().clone();
        match sink {
            Some(sink) => sink(event),
            None => {
                {
                    let mut events = self.events.lock();
                    if events.len() < 256 {
                        events.push(event);
                    }
                }
                if let Some(waker) = self.waker.lock().clone() {
                    waker();
                }
            }
        }
    }

    fn set_position(&self, seconds: f64) {
        self.heard_bits.store(seconds.to_bits(), Ordering::Relaxed);
        self.consumed_bits.store(seconds.to_bits(), Ordering::Relaxed);
        self.advancing_bits.store(0f64.to_bits(), Ordering::Relaxed);
        self.position_nanos.store(self.now_nanos(), Ordering::Relaxed);
    }
}

/// Handle to the playback engine. Commands are queued to the engine thread; DSP settings and
/// status go through shared state, so they never wait on decoding.
pub struct PlaybackEngine {
    shared: Arc<Shared>,
    commands: Arc<CommandQueue>,
    thread: Option<JoinHandle<()>>,
}

impl PlaybackEngine {
    pub fn new() -> Result<Self> {
        let shared = Arc::new(Shared::new());
        let commands = Arc::new(CommandQueue::new());
        let worker_shared = shared.clone();
        let worker_commands = commands.clone();
        let thread = thread::Builder::new()
            .name("playhead-playback".into())
            .spawn(move || Engine::new(worker_shared, worker_commands).run())
            .map_err(|error| CoreError::Other(error.to_string()))?;
        Ok(Self { shared, commands, thread: Some(thread) })
    }

    /// Delivers events as they happen instead of queueing them for `take_events`.
    pub fn set_event_sink(&self, sink: Option<EventSink>) {
        *self.shared.sink.lock() = sink;
    }

    /// Registers a lightweight wakeup callback fired whenever an event is queued for `take_events`,
    /// so UI stores can react immediately without high-rate polling.
    pub fn set_event_waker(&self, waker: Option<EventWaker>) {
        *self.shared.waker.lock() = waker;
    }

    pub fn take_events(&self) -> Vec<PlaybackEvent> {
        std::mem::take(&mut *self.shared.events.lock())
    }

    pub fn load(&self, path: PathBuf, token: u64, position: f64, fallback_duration: Option<f64>) {
        self.load_cue(path, token, position, fallback_duration, None, None);
    }

    pub fn load_cue(
        &self,
        path: PathBuf,
        token: u64,
        position: f64,
        fallback_duration: Option<f64>,
        cue_start: Option<f64>,
        cue_end: Option<f64>,
    ) {
        self.send(Command::Load {
            path,
            token,
            position,
            fallback_duration,
            cue_start,
            cue_end,
        });
    }

    /// Loads an HTTP/HTTPS audio stream (WebDAV, Subsonic, Jellyfin, or direct stream URL) into
    /// the native playback and DSP engine.
    pub fn load_url(
        &self,
        url: String,
        headers: Vec<(String, String)>,
        extension: Option<String>,
        token: u64,
        position: f64,
        fallback_duration: Option<f64>,
    ) {
        self.send(Command::LoadUrl {
            url,
            headers,
            extension,
            token,
            position,
            fallback_duration,
        });
    }

    pub fn play(&self) {
        // Set eagerly so a status read right after play() already reports playing.
        if self.shared.token.load(Ordering::Relaxed) != 0 {
            self.shared.playing.store(true, Ordering::Release);
        }
        self.send(Command::Play);
    }

    pub fn pause(&self) {
        self.shared.playing.store(false, Ordering::Release);
        self.send(Command::Pause);
    }

    pub fn seek(&self, seconds: f64) {
        if seconds.is_finite() {
            self.shared.set_position(seconds.max(0.0));
        }
        self.send(Command::Seek(seconds));
    }

    pub fn set_rate(&self, rate: f64, preserve_pitch: bool) {
        self.send(Command::SetRate { rate, preserve_pitch });
    }

    /// Switches local hardware output to a named device (`None` = follow system default).
    pub fn set_output_device(&self, name: Option<String>) {
        self.send(Command::SetOutputDevice(name));
    }

    /// Updates audiophile output configuration (Exclusive Mode, Auto Sample-Rate, Memory Play, Resampler Quality).
    pub fn set_audiophile_config(&self, config: AudiophileConfig) {
        self.send(Command::SetAudiophileConfig(config));
    }

    /// Controls whether playback automatically pauses when headphones or an external DAC disconnect.
    pub fn set_auto_pause_on_disconnect(&self, enabled: bool) {
        self.send(Command::SetAutoPauseOnDisconnect(enabled));
    }

    /// Returns a snapshot of the live audio signal path (source → DSP → resampler → output hardware).
    pub fn signal_path(&self) -> SignalPath {
        let mut path = self.shared.signal_path.lock().clone();
        let dsp = self.shared.dsp.lock();
        let active_eq = if !dsp.parametric_bands.is_empty() {
            dsp.parametric_bands.iter().filter(|b| b.is_active()).count()
        } else {
            dsp.gains_db.iter().filter(|g| g.abs() > 1e-4).count()
        };
        let eq_or_preamp = active_eq > 0 || dsp.preamp_db.abs() > 1e-4;
        let boost_active = (dsp.boost_gain - 1.0).abs() > 1e-4;
        path.eq_bands_active = if dsp.processing_enabled { active_eq } else { 0 };
        path.crossfeed_active = dsp.processing_enabled && dsp.crossfeed_enabled;
        path.dsp_active = dsp.processing_enabled && (eq_or_preamp || boost_active || dsp.crossfeed_enabled);
        path.volume_attenuated = dsp.muted || (dsp.volume - 1.0).abs() > 1e-4;
        path
    }

    /// Pre-opens the next track for sample-accurate gapless playback (or crossfade).
    pub fn queue_next(&self, path: PathBuf, token: u64, fallback_duration: Option<f64>) {
        self.queue_next_cue(path, token, fallback_duration, None, None);
    }

    pub fn queue_next_cue(
        &self,
        path: PathBuf,
        token: u64,
        fallback_duration: Option<f64>,
        cue_start: Option<f64>,
        cue_end: Option<f64>,
    ) {
        self.send(Command::QueueNext {
            path,
            token,
            fallback_duration,
            cue_start,
            cue_end,
        });
    }

    /// Clears any pre-queued next track.
    pub fn clear_next(&self) {
        self.send(Command::ClearNext);
    }

    /// Sets crossfade duration in seconds (`0.0` = pure gapless).
    pub fn set_crossfade(&self, seconds: f64) {
        let clamped = if seconds.is_finite() { seconds.clamp(0.0, 12.0) } else { 0.0 };
        self.send(Command::SetCrossfade(clamped));
    }

    pub fn unload(&self) {
        self.shared.playing.store(false, Ordering::Release);
        self.send(Command::Unload);
    }

    pub fn set_dsp(&self, settings: DspSettings) {
        let mut current = self.shared.dsp.lock();
        if *current != settings {
            *current = settings.clone();
            drop(current);
            *self.shared.dsp_pending.lock() = Some(settings);
            let retired = self.shared.dsp_retired.lock().take();
            drop(retired);
        }
    }

    /// Heard position `(token, seconds)` extrapolated to now, without consuming meter peaks.
    pub fn live_position(&self) -> (u64, f64) {
        let (token, position, _) = self.live_playback();
        (token, position)
    }

    /// Heard position and media advancement rate `(token, seconds, advancing)` extrapolated to now,
    /// without consuming meter peaks.
    pub fn live_playback(&self) -> (u64, f64, f64) {
        let shared = &self.shared;
        let token = shared.token.load(Ordering::Relaxed);
        let playing = shared.playing.load(Ordering::Relaxed);
        let duration = f64::from_bits(shared.duration_bits.load(Ordering::Relaxed));
        let advancing = if playing {
            f64::from_bits(shared.advancing_bits.load(Ordering::Relaxed))
        } else {
            0.0
        };
        let mut position = f64::from_bits(shared.heard_bits.load(Ordering::Relaxed));
        if advancing > 0.0 {
            let since = shared
                .now_nanos()
                .saturating_sub(shared.position_nanos.load(Ordering::Relaxed)) as f64
                / 1e9;
            position += advancing * since.min(MAX_EXTRAPOLATION_SECONDS);
        }
        if duration > 0.0 {
            position = position.min(duration);
        }
        (token, position.max(0.0), advancing)
    }

    /// Atomically reads and resets `(peak_left, peak_right, limiter_reduction_db)` for open level
    /// meters without running a full `status()` poll.
    pub fn take_peaks(&self) -> (f32, f32, f32) {
        let shared = &self.shared;
        let left = f32::from_bits(shared.peak_left.swap(0, Ordering::Relaxed));
        let right = f32::from_bits(shared.peak_right.swap(0, Ordering::Relaxed));
        let reduction = f32::from_bits(shared.reduction.swap(0, Ordering::Relaxed));
        (left, right, -reduction)
    }

    pub fn status(&self) -> PlaybackStatus {
        let shared = &self.shared;
        let (token, position, advancing) = self.live_playback();
        let playing = shared.playing.load(Ordering::Relaxed);
        let duration = f64::from_bits(shared.duration_bits.load(Ordering::Relaxed));
        let (peak_left, peak_right, limiter_reduction_db) = self.take_peaks();
        PlaybackStatus {
            token,
            playing,
            position,
            duration,
            advancing,
            buffering: playing && shared.starved.load(Ordering::Relaxed),
            ended: shared.track_ended.load(Ordering::Relaxed),
            peak_left,
            peak_right,
            limiter_reduction_db,
            sample_rate: shared.sample_rate.load(Ordering::Relaxed),
        }
    }

    fn send(&self, command: Command) {
        self.commands.send(command);
    }
}

impl Drop for PlaybackEngine {
    fn drop(&mut self) {
        self.set_event_sink(None);
        self.set_event_waker(None);
        self.commands.send(Command::Shutdown);
        self.commands.close();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Audio callback side
// ---------------------------------------------------------------------------------------------

struct CallbackState {
    shared: Arc<Shared>,
    samples: rtrb::Consumer<f32>,
    markers: rtrb::Consumer<Marker>,
    consumed: u64,
    marker: Option<Marker>,
    generation: u64,
    ended: bool,
    sample_rate: f64,
    scratch: Vec<f32>,
    dsp: DspChain,
    transport: f64,
    transport_step: f64,
    /// Set while the output carries DoP: samples are DoP words that must reach the DAC exactly.
    dop: Option<DopStamp>,
}

impl CallbackState {
    fn sync_generation(&mut self) {
        let generation = self.shared.generation.load(Ordering::Acquire);
        if generation == self.generation {
            return;
        }
        self.generation = generation;
        let flush_before = self.shared.flush_before.load(Ordering::Acquire);
        if self.consumed < flush_before {
            let skip = ((flush_before - self.consumed) as usize).min(self.samples.slots() / CHANNELS);
            if let Ok(chunk) = self.samples.read_chunk(skip * CHANNELS) {
                chunk.commit_all();
            }
            self.consumed += skip as u64;
        }
        // Discard transitions along with the audio we skipped. Adopting one here
        // would overwrite the new track's token and duration after a seek/load.
        while self.markers.peek().is_ok_and(|m| {
            m.frame < flush_before || (m.frame == flush_before && (m.transition.is_some() || m.end))
        }) {
            let _ = self.markers.pop();
        }
        self.ended = false;
        // The old mapping no longer applies; the run's own marker sits at `flush_before`.
        self.marker = None;
        // New material fades in instead of clicking.
        self.transport = 0.0;
    }

    fn sync_dsp(&mut self) {
        let Some(settings) = self.shared.dsp_pending.try_lock().and_then(|mut slot| slot.take()) else {
            return;
        };
        let old = self.dsp.apply(settings);
        // The engine empties this slot on every settings change, so it is almost always free;
        // in the rare case it isn't, the old settings are dropped here.
        if let Some(mut retired) = self.shared.dsp_retired.try_lock() {
            if retired.is_none() {
                *retired = Some(old);
            }
        }
    }

    fn adopt_markers(&mut self) {
        while let Ok(marker) = self.markers.peek() {
            if marker.frame > self.consumed {
                break;
            }
            let adopted = *marker;
            self.marker = Some(adopted);
            let _ = self.markers.pop();
            if let Some((token, duration)) = adopted.transition {
                self.shared.token.store(token, Ordering::Relaxed);
                self.shared.duration_bits.store(duration.to_bits(), Ordering::Relaxed);
                // Announced by the engine thread: the sink is not real-time safe.
                self.shared.transition_pending.store(token, Ordering::Release);
            }
        }
    }

    fn render(&mut self, frames: usize, latency_seconds: f64) {
        if self.scratch.len() < frames * CHANNELS {
            self.scratch.resize(frames * CHANNELS, 0.0);
        }
        self.sync_generation();
        self.adopt_markers();
        self.sync_dsp();

        let playing = self.shared.playing.load(Ordering::Acquire);
        // While pausing, only consume what the fade-out needs.
        let budget = if playing {
            frames
        } else if self.dop.is_some() {
            0
        } else {
            ((self.transport / self.transport_step).ceil() as usize).min(frames)
        };
        let mut filled = 0usize;
        let mut starved = false;
        while filled < budget && !self.ended {
            self.adopt_markers();
            if let Some(marker) = self.marker {
                if marker.end && self.consumed >= marker.frame {
                    self.ended = true;
                    self.shared.ended.store(true, Ordering::Release);
                    break;
                }
            }
            let until_marker = match self.markers.peek() {
                Ok(next) => (next.frame - self.consumed) as usize,
                Err(_) => usize::MAX,
            };
            let available = self.samples.slots() / CHANNELS;
            let take = (budget - filled).min(until_marker).min(available);
            if take == 0 {
                starved = until_marker != 0;
                break;
            }
            let Ok(chunk) = self.samples.read_chunk(take * CHANNELS) else {
                starved = true;
                break;
            };
            let (first, second) = chunk.as_slices();
            let start = filled * CHANNELS;
            self.scratch[start..start + first.len()].copy_from_slice(first);
            self.scratch[start + first.len()..start + first.len() + second.len()]
                .copy_from_slice(second);
            chunk.commit_all();
            self.consumed += take as u64;
            filled += take;
        }
        self.scratch[filled * CHANNELS..frames * CHANNELS].fill(0.0);

        let block = &mut self.scratch[..frames * CHANNELS];
        let mut peak_left = 0.0f32;
        let mut peak_right = 0.0f32;
        let mut deepest = 0.0;
        if let Some(stamp) = self.dop.as_mut() {
            // DoP words reach the DAC exactly: no volume, EQ or fades, and silence when muted.
            stamp.stamp(block, if self.dsp.muted() { 0 } else { filled });
            self.transport = if playing { 1.0 } else { 0.0 };
        } else {
            deepest = self.dsp.process(block);
            let target = if playing { 1.0 } else { 0.0 };
            for frame in block.as_chunks_mut::<CHANNELS>().0 {
                if self.transport != target {
                    self.transport = if target > self.transport {
                        (self.transport + self.transport_step).min(1.0)
                    } else {
                        (self.transport - self.transport_step).max(0.0)
                    };
                }
                if self.transport < 1.0 {
                    let gain = self.transport as f32;
                    frame[0] *= gain;
                    frame[1] *= gain;
                }
                peak_left = peak_left.max(frame[0].abs());
                peak_right = peak_right.max(frame[1].abs());
            }
        }

        let shared = &self.shared;
        shared.peak_left.fetch_max(peak_left.to_bits(), Ordering::Relaxed);
        shared.peak_right.fetch_max(peak_right.to_bits(), Ordering::Relaxed);
        if deepest < 0.0 {
            shared.reduction.fetch_max((-deepest as f32).to_bits(), Ordering::Relaxed);
        }
        shared.starved.store(playing && starved && !self.ended, Ordering::Relaxed);

        if let Some(marker) = self.marker {
            let consumed_position = marker.source_seconds
                + (self.consumed - marker.frame) as f64 * marker.seconds_per_frame;
            let media_rate = marker.seconds_per_frame * self.sample_rate;
            let heard = (consumed_position - latency_seconds * media_rate).max(marker.source_seconds);
            let advancing = if playing && filled == frames && !self.ended { media_rate } else { 0.0 };
            shared.consumed_bits.store(consumed_position.to_bits(), Ordering::Relaxed);
            shared.heard_bits.store(heard.min(consumed_position).to_bits(), Ordering::Relaxed);
            shared.advancing_bits.store(advancing.to_bits(), Ordering::Relaxed);
            shared.position_nanos.store(shared.now_nanos(), Ordering::Relaxed);
        }
    }
}

fn write_output<T: SizedSample + FromSample<f32>>(data: &mut [T], stereo: &[f32], channels: usize) {
    for (frame, output) in data.chunks_exact_mut(channels).enumerate() {
        let left = stereo[frame * CHANNELS];
        let right = stereo[frame * CHANNELS + 1];
        if channels == 1 {
            output[0] = T::from_sample((left + right) * 0.5);
        } else {
            output[0] = T::from_sample(left);
            output[1] = T::from_sample(right);
            for extra in output.iter_mut().skip(2) {
                *extra = T::EQUILIBRIUM;
            }
        }
    }
}

fn write_output_i16(
    data: &mut [i16],
    stereo: &[f32],
    channels: usize,
    mut dither: Option<&mut TpdfDither>,
) {
    let mut quantize = |sample: f32| match dither.as_deref_mut() {
        Some(dither) => dither.quantize_i16(sample),
        None => crate::dsp::exact_i16(sample),
    };
    for (frame, output) in data.chunks_exact_mut(channels).enumerate() {
        let left = stereo[frame * CHANNELS];
        let right = stereo[frame * CHANNELS + 1];
        if channels == 1 {
            output[0] = quantize((left + right) * 0.5);
        } else {
            output[0] = quantize(left);
            output[1] = quantize(right);
            for extra in output.iter_mut().skip(2) {
                *extra = 0;
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Engine thread
// ---------------------------------------------------------------------------------------------

enum OutputStream {
    #[cfg(test)]
    InMemory,
    Cpal(cpal::Stream),
    #[cfg(target_os = "windows")]
    WasapiExclusive(wasapi_exclusive::WasapiExclusiveStream),
}

impl OutputStream {
    fn play(&self) -> Result<()> {
        match self {
            #[cfg(test)]
            Self::InMemory => Ok(()),
            Self::Cpal(stream) => stream
                .play()
                .map_err(|error| CoreError::Other(error.to_string())),
            #[cfg(target_os = "windows")]
            Self::WasapiExclusive(stream) => stream.play().map_err(CoreError::Other),
        }
    }

    fn pause(&self) -> Result<()> {
        match self {
            #[cfg(test)]
            Self::InMemory => Ok(()),
            Self::Cpal(stream) => stream
                .pause()
                .map_err(|error| CoreError::Other(error.to_string())),
            #[cfg(target_os = "windows")]
            Self::WasapiExclusive(stream) => stream.pause().map_err(CoreError::Other),
        }
    }
}

struct Output {
    stream: OutputStream,
    samples: rtrb::Producer<f32>,
    markers: rtrb::Producer<Marker>,
    written: u64,
    sample_rate: u32,
    device_name: String,
    #[allow(dead_code)]
    device_id: Option<cpal::DeviceId>,
    running: bool,
    hal_status: HalStatus,
    /// The stream carries DoP words.
    dop: bool,
    /// DoP carrier rate that failed on this output and fell back to PCM, so we don't repeatedly
    /// tear down and retry DoP on non-DoP devices or break DSD→PCM gapless transitions.
    dop_failed_rate: Option<u32>,
    /// RAII CoreAudio Hog Mode guard — releases the DAC automatically when `Output` is dropped.
    _hog: Option<HogGuard>,
}

impl Output {
    fn dop_already_failed(&self, dop_rate: u32) -> bool {
        Engine::dop_already_failed_on(&self.hal_status, self.dop_failed_rate, dop_rate)
    }

    /// Whether reopening this output can actually change the DAC's hardware sample rate.
    /// On Windows, shared WASAPI is locked to the OS mix format so rate switching requires
    /// active WASAPI Exclusive mode.
    fn can_switch_sample_rate(&self) -> bool {
        if coreaudio_hal::sample_rate_requires_exclusive() {
            self.hal_status.exclusive_active && self.hal_status.transport.supports_direct_hal()
        } else {
            self.hal_status.transport.supports_direct_hal()
        }
    }

    fn build(
        shared: &Arc<Shared>,
        host: &cpal::Host,
        preferred: Option<&str>,
        source_rate: Option<u32>,
        audiophile: AudiophileConfig,
        dop: bool,
    ) -> Result<Self> {
        // DoP needs the DAC clocked at exactly the DoP rate, whatever the rate setting.
        let auto_sample_rate = audiophile.auto_sample_rate || dop;

        #[cfg(target_os = "windows")]
        let mut windows_exclusive_blocked = false;

        #[cfg(target_os = "windows")]
        if audiophile.exclusive_mode {
            match wasapi_exclusive::open(shared, preferred, source_rate, auto_sample_rate, dop) {
                Ok(opened) => {
                    if dop
                        && !dop::output_carries_dop(
                            &opened.hal_status,
                            opened.sample_rate,
                            source_rate.unwrap_or(0),
                        )
                    {
                        return Err(CoreError::Unsupported(
                            "the DAC isn't held exclusively at the DoP rate in a 24-bit integer format"
                                .into(),
                        ));
                    }
                    let device_id = preferred
                        .and_then(|wanted| {
                            host.output_devices().ok()?.find(|d| {
                                d.description()
                                    .map(|desc| desc.name() == wanted)
                                    .unwrap_or(false)
                            })
                        })
                        .or_else(|| host.default_output_device())
                        .and_then(|d| d.id().ok());
                    shared
                        .sample_rate
                        .store(opened.sample_rate, Ordering::Relaxed);
                    shared.stream_failed.store(false, Ordering::Relaxed);
                    shared.emit(PlaybackEvent::Output {
                        device: opened.device_name.clone(),
                        sample_rate: opened.sample_rate,
                        channels: opened.channels as u16,
                    });
                    return Ok(Self {
                        stream: OutputStream::WasapiExclusive(opened.stream),
                        samples: opened.samples,
                        markers: opened.markers,
                        written: 0,
                        sample_rate: opened.sample_rate,
                        device_name: opened.device_name,
                        device_id,
                        running: false,
                        hal_status: opened.hal_status,
                        dop,
                        dop_failed_rate: None,
                        _hog: None,
                    });
                }
                Err(wasapi_exclusive::ExclusiveOpenError::NotDirectHardware) => {
                    // Bluetooth or virtual endpoint: stay in shared mode.
                }
                Err(wasapi_exclusive::ExclusiveOpenError::Busy) => {
                    if dop {
                        return Err(CoreError::Unsupported(
                            "another app holds exclusive access to the DAC".into(),
                        ));
                    }
                    windows_exclusive_blocked = true;
                }
                Err(wasapi_exclusive::ExclusiveOpenError::Unavailable(reason)) => {
                    if dop {
                        return Err(CoreError::Unsupported(reason));
                    }
                    eprintln!("WASAPI exclusive output unavailable, playing shared: {reason}");
                }
            }
        }

        let (hog, mut hal_status) = coreaudio_hal::prepare_output(
            preferred,
            source_rate,
            audiophile.exclusive_mode,
            auto_sample_rate,
        );
        #[cfg(target_os = "windows")]
        if windows_exclusive_blocked {
            hal_status.exclusive_blocked = true;
        }
        let device = preferred
            .and_then(|wanted| {
                host.output_devices().ok()?.find(|d| {
                    d.description()
                        .map(|desc| desc.name() == wanted)
                        .unwrap_or(false)
                })
            })
            .or_else(|| host.default_output_device())
            .ok_or_else(|| CoreError::Other("No audio output device".into()))?;
        let supported = device
            .default_output_config()
            .map_err(|error| CoreError::Other(error.to_string()))?;
        let sample_rate = if !coreaudio_hal::sample_rate_requires_exclusive()
            && hal_status.transport.supports_direct_hal()
            && auto_sample_rate
        {
            hal_status.hardware_rate.unwrap_or_else(|| supported.sample_rate())
        } else {
            supported.sample_rate()
        };
        let channels = supported.channels() as usize;
        if channels == 0 || sample_rate == 0 {
            return Err(CoreError::Other("Unusable audio output configuration".into()));
        }
        if dop && !dop::format_carries_dop(supported.sample_format(), channels) {
            return Err(CoreError::Unsupported("the output format can't carry DoP".into()));
        }
        let capacity = ((sample_rate as f64 * RING_SECONDS).ceil() as usize) * CHANNELS;
        let (samples, samples_consumer) = rtrb::RingBuffer::<f32>::new(capacity);
        let (markers, markers_consumer) = rtrb::RingBuffer::<Marker>::new(MARKER_CAPACITY);

        // A fresh ring starts at frame 0, so the callback must not apply an older flush.
        shared.flush_before.store(0, Ordering::Release);
        let generation = shared.generation.load(Ordering::Acquire);
        let state = CallbackState {
            shared: shared.clone(),
            samples: samples_consumer,
            markers: markers_consumer,
            consumed: 0,
            marker: None,
            generation,
            ended: false,
            sample_rate: sample_rate as f64,
            scratch: vec![0.0; 16_384 * CHANNELS],
            dsp: DspChain::new(sample_rate as f64, {
                shared.dsp_pending.lock().take();
                shared.dsp.lock().clone()
            }),
            transport: 0.0,
            transport_step: 1.0 / (TRANSPORT_FADE_SECONDS * sample_rate as f64),
            dop: dop.then(DopStamp::default),
        };

        let mut config = supported.config();
        config.sample_rate = sample_rate;
        let stream = match supported.sample_format() {
            SampleFormat::F32 => Self::open::<f32>(&device, config, state, channels, shared),
            SampleFormat::F64 => Self::open::<f64>(&device, config, state, channels, shared),
            SampleFormat::I16 => Self::open_i16(&device, config, state, channels, shared),
            SampleFormat::I32 => Self::open::<i32>(&device, config, state, channels, shared),
            SampleFormat::I24 => Self::open::<cpal::I24>(&device, config, state, channels, shared),
            SampleFormat::U16 => Self::open::<u16>(&device, config, state, channels, shared),
            SampleFormat::U8 => Self::open::<u8>(&device, config, state, channels, shared),
            SampleFormat::I8 => Self::open::<i8>(&device, config, state, channels, shared),
            other => Err(CoreError::Unsupported(format!("Output sample format {other:?}"))),
        }?;

        let device_name = device
            .description()
            .map(|description| description.name().to_string())
            .unwrap_or_else(|_| "Audio output".into());
        coreaudio_hal::settle_output_format(&mut hal_status);
        if dop && !dop::output_carries_dop(&hal_status, sample_rate, source_rate.unwrap_or(0)) {
            return Err(CoreError::Unsupported(
                "the DAC isn't held exclusively at the DoP rate in a 24-bit integer format".into(),
            ));
        }
        shared.sample_rate.store(sample_rate, Ordering::Relaxed);
        shared.stream_failed.store(false, Ordering::Relaxed);
        shared.emit(PlaybackEvent::Output {
            device: device_name.clone(),
            sample_rate,
            channels: channels as u16,
        });
        Ok(Self {
            stream: OutputStream::Cpal(stream),
            samples,
            markers,
            written: 0,
            sample_rate,
            device_name,
            device_id: device.id().ok(),
            running: false,
            hal_status,
            dop,
            dop_failed_rate: None,
            _hog: hog,
        })
    }

    fn open_i16(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        mut state: CallbackState,
        channels: usize,
        shared: &Arc<Shared>,
    ) -> Result<cpal::Stream> {
        let error_shared = shared.clone();
        let mut dither = TpdfDither::default();
        device
            .build_output_stream::<i16, _, _>(
                config,
                move |data: &mut [i16], info: &cpal::OutputCallbackInfo| {
                    let frames = data.len() / channels;
                    let timestamp = info.timestamp();
                    let latency = timestamp
                        .playback
                        .checked_duration_since(timestamp.callback)
                        .map(|latency| latency.as_secs_f64())
                        .unwrap_or(0.0)
                        .min(1.0);
                    state.render(frames, latency);
                    // Untouched audio converts exactly, so 16-bit sources stay bit-perfect;
                    // anything the chain changed is dithered.
                    let exact = state.dsp.was_exact() && state.transport == 1.0;
                    write_output_i16(
                        data,
                        &state.scratch[..frames * CHANNELS],
                        channels,
                        (!exact).then_some(&mut dither),
                    );
                },
                move |error: cpal::Error| match error.kind() {
                    cpal::ErrorKind::Xrun => {}
                    #[cfg(target_os = "macos")]
                    cpal::ErrorKind::DeviceChanged => {}
                    _ => error_shared.stream_failed.store(true, Ordering::Release),
                },
                None,
            )
            .map_err(|error| CoreError::Other(error.to_string()))
    }

    fn open<T: SizedSample + FromSample<f32> + 'static>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        mut state: CallbackState,
        channels: usize,
        shared: &Arc<Shared>,
    ) -> Result<cpal::Stream> {
        let error_shared = shared.clone();
        device
            .build_output_stream::<T, _, _>(
                config,
                move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
                    let frames = data.len() / channels;
                    let timestamp = info.timestamp();
                    let latency = timestamp
                        .playback
                        .checked_duration_since(timestamp.callback)
                        .map(|latency| latency.as_secs_f64())
                        .unwrap_or(0.0)
                        .min(1.0);
                    state.render(frames, latency);
                    write_output(data, &state.scratch[..frames * CHANNELS], channels);
                },
                move |error: cpal::Error| match error.kind() {
                    cpal::ErrorKind::Xrun => {}
                    // CoreAudio reroutes to the new default itself; other backends need a rebuild.
                    #[cfg(target_os = "macos")]
                    cpal::ErrorKind::DeviceChanged => {}
                    _ => error_shared.stream_failed.store(true, Ordering::Release),
                },
                None,
            )
            .map_err(|error| CoreError::Other(error.to_string()))
    }

    fn set_running(&mut self, running: bool) -> Result<()> {
        if running == self.running {
            return Ok(());
        }
        if running {
            self.stream.play()?;
        } else {
            self.stream.pause()?;
        }
        self.running = running;
        Ok(())
    }

    /// Starts a new run of audio at `source_seconds`, discarding everything queued before it.
    fn restart(&mut self, shared: &Shared, source_seconds: f64, seconds_per_frame: f64) -> bool {
        let marker = Marker {
            frame: self.written,
            source_seconds,
            seconds_per_frame,
            end: false,
            transition: None,
        };
        if self.markers.push(marker).is_err() {
            return false;
        }
        shared.flush_before.store(self.written, Ordering::Release);
        shared.generation.fetch_add(1, Ordering::AcqRel);
        shared.ended.store(false, Ordering::Release);
        true
    }

    fn push_transition(
        &mut self,
        source_seconds: f64,
        seconds_per_frame: f64,
        token: u64,
        duration: f64,
    ) -> bool {
        let marker = Marker {
            frame: self.written,
            source_seconds,
            seconds_per_frame,
            end: false,
            transition: Some((token, duration)),
        };
        self.markers.push(marker).is_ok()
    }

    fn push_end(&mut self, source_seconds: f64, seconds_per_frame: f64) -> bool {
        let marker = Marker {
            frame: self.written,
            source_seconds,
            seconds_per_frame,
            end: true,
            transition: None,
        };
        self.markers.push(marker).is_ok()
    }

    fn buffered_frames(&self) -> usize {
        (self.samples.buffer().capacity() - self.samples.slots()) / CHANNELS
    }

    fn free_frames(&self) -> usize {
        self.samples.slots() / CHANNELS
    }

    /// Writes as many whole frames from `samples` as fit and returns how many samples went in.
    fn write(&mut self, samples: &[f32]) -> usize {
        let frames = (samples.len() / CHANNELS).min(self.free_frames());
        if frames == 0 {
            return 0;
        }
        let count = frames * CHANNELS;
        let (pushed, _rest) = self.samples.push_partial_slice(&samples[..count]);
        let written = pushed.len() / CHANNELS * CHANNELS;
        self.written += (written / CHANNELS) as u64;
        written
    }
}

struct StretchStage {
    stretch: Stretch,
    rate: f64,
    preroll: Vec<f32>,
    preroll_needed: usize,
    discard: usize,
    fraction: f64,
    output: Vec<f32>,
}

impl StretchStage {
    fn feed(&mut self, mut input: &[f32], out: &mut Vec<f32>) {
        if self.preroll_needed > 0 {
            let take = (input.len() / CHANNELS).min(self.preroll_needed);
            self.preroll.extend_from_slice(&input[..take * CHANNELS]);
            self.preroll_needed -= take;
            input = &input[take * CHANNELS..];
            if self.preroll_needed == 0 {
                self.stretch.seek(&self.preroll, self.rate);
            }
        }
        let frames = input.len() / CHANNELS;
        if frames == 0 {
            return;
        }
        self.fraction += frames as f64 / self.rate;
        let out_frames = self.fraction.floor() as usize;
        self.fraction -= out_frames as f64;
        self.output.clear();
        self.output.resize(out_frames * CHANNELS, 0.0);
        self.stretch.process(input, &mut self.output);
        self.emit(out);
    }

    fn finish(&mut self, out: &mut Vec<f32>) {
        if self.preroll_needed > 0 {
            self.preroll.resize(self.preroll.len() + self.preroll_needed * CHANNELS, 0.0);
            self.preroll_needed = 0;
            self.stretch.seek(&self.preroll, self.rate);
        }
        let tail = self.stretch.output_latency();
        self.output.clear();
        self.output.resize(tail * CHANNELS, 0.0);
        self.stretch.flush(&mut self.output);
        self.emit(out);
    }

    fn emit(&mut self, out: &mut Vec<f32>) {
        let frames = self.output.len() / CHANNELS;
        let skip = frames.min(self.discard);
        self.discard -= skip;
        out.extend_from_slice(&self.output[skip * CHANNELS..]);
    }
}

/// Source → stereo → resample → optional time stretch, producing frames at the device rate.
struct Pipeline {
    resampler: StreamResampler,
    stretch: Option<StretchStage>,
    seconds_per_frame: f64,
    scratch: Vec<f32>,
}

impl Pipeline {
    fn process(&mut self, stereo: &[f32], out: &mut Vec<f32>) -> Result<()> {
        match self.stretch.as_mut() {
            None => self.resampler.process(stereo, out),
            Some(stage) => {
                self.scratch.clear();
                self.resampler.process(stereo, &mut self.scratch)?;
                stage.feed(&self.scratch, out);
                Ok(())
            }
        }
    }

    fn finish(&mut self, out: &mut Vec<f32>) -> Result<()> {
        match self.stretch.as_mut() {
            None => self.resampler.flush(out),
            Some(stage) => {
                self.scratch.clear();
                self.resampler.flush(&mut self.scratch)?;
                stage.feed(&self.scratch, out);
                stage.finish(out);
                Ok(())
            }
        }
    }
}

struct Track {
    token: u64,
    file: AudioFile,
    duration: f64,
    memory_buffered: bool,
    pipeline: Option<Pipeline>,
    /// Device-rate stereo frames waiting for ring space.
    pending: Vec<f32>,
    pending_offset: usize,
    /// Source is exhausted, but the resampler may still need the next file's input.
    source_ended: bool,
    eof: bool,
    end_pushed: bool,
    segment_start: f64,
    produced_frames: u64,
    decoded: Vec<f32>,
    stereo: Vec<f32>,
}

impl Track {
    /// Keep the filter history and fractional phase across compatible tracks.
    /// The first output from the next input still belongs before the marker.
    fn finish_segment(&mut self, next: Option<&mut Track>) {
        self.eof = true;
        let Some(pipeline) = self.pipeline.as_mut() else {
            return;
        };
        let Some(next) = next.filter(|next| {
            self.file.sample_rate == next.file.sample_rate
                && pipeline.stretch.is_none()
                && !pipeline.resampler.is_bypassed()
                && next.pipeline.is_none()
        }) else {
            let _ = pipeline.finish(&mut self.pending);
            return;
        };
        let tail = pipeline.resampler.remaining_output_frames() * CHANNELS;
        while self.pending.len() < tail {
            if !matches!(next.file.next_chunk(&mut next.decoded), Ok(Some(_))) {
                let _ = pipeline.finish(&mut self.pending);
                next.eof = true;
                break;
            }
            to_stereo(&next.decoded, next.file.channels, &mut next.stereo);
            if pipeline.process(&next.stereo, &mut self.pending).is_err() {
                next.eof = true;
                break;
            }
        }
        if self.pending.len() > tail {
            next.pending = self.pending.split_off(tail);
        }
        next.pipeline = self.pipeline.take();
    }

    fn end_position(&self) -> f64 {
        let seconds_per_frame = self.pipeline.as_ref().map(|p| p.seconds_per_frame).unwrap_or(0.0);
        self.segment_start + self.produced_frames as f64 * seconds_per_frame
    }
}

struct Crossfade {
    total_frames: u64,
    done_frames: u64,
}

struct Engine {
    shared: Arc<Shared>,
    commands: Arc<CommandQueue>,
    host: cpal::Host,
    output: Option<Output>,
    preferred_output_device: Option<String>,
    audiophile: AudiophileConfig,
    auto_pause_on_disconnect: bool,
    track: Option<Track>,
    /// The producer can be two seconds ahead of the device. Keep the audible
    /// decoder until the callback confirms it crossed the transition marker.
    outgoing: Option<Track>,
    next_track: Option<Track>,
    crossfade_seconds: f64,
    crossfade: Option<Crossfade>,
    crossfade_mix: Vec<f32>,
    rate: f64,
    preserve_pitch: bool,
    paused_at: Option<Instant>,
    last_device_poll: Instant,
    output_retry_at: Option<Instant>,
}

impl Engine {
    fn new(shared: Arc<Shared>, commands: Arc<CommandQueue>) -> Self {
        Self {
            shared,
            commands,
            host: cpal::default_host(),
            output: None,
            preferred_output_device: None,
            audiophile: AudiophileConfig::default(),
            auto_pause_on_disconnect: true,
            track: None,
            outgoing: None,
            next_track: None,
            crossfade_seconds: 0.0,
            crossfade: None,
            crossfade_mix: Vec::new(),
            rate: 1.0,
            preserve_pitch: true,
            paused_at: None,
            last_device_poll: Instant::now(),
            output_retry_at: None,
        }
    }

    fn run(mut self) {
        loop {
            let busy = self.wants_to_produce();
            let command = if busy {
                match self.commands.try_recv() {
                    RecvResult::Command(command) => Some(command),
                    RecvResult::Timeout => None,
                    RecvResult::Disconnected => break,
                }
            } else {
                let playing = self.shared.playing.load(Ordering::Relaxed);
                let output_running = self.output.as_ref().is_some_and(|output| output.running);
                if !playing && !output_running && self.output_retry_at.is_none() {
                    // Completely idle: park the thread until the next playback command arrives.
                    match self.commands.recv() {
                        Some(command) => Some(command),
                        None => break,
                    }
                } else {
                    let wait = self.idle_wait_duration(playing, output_running);
                    match self.commands.recv_timeout(wait) {
                        RecvResult::Command(command) => Some(command),
                        RecvResult::Timeout => None,
                        RecvResult::Disconnected => break,
                    }
                }
            };
            if let Some(command) = command {
                if !self.handle(command) {
                    break;
                }
                continue;
            }
            self.housekeeping();
            if self.wants_to_produce() {
                self.produce();
            }
        }
        self.output = None;
        coreaudio_hal::restore_sample_rates();
    }

    /// Computes how long the worker can sleep cleanly on its condvar before needing to refill the
    /// 2-second ring buffer or perform housekeeping (EOF, gapless handoff, device poll, idle close).
    fn idle_wait_duration(&self, playing: bool, output_running: bool) -> Duration {
        let now = Instant::now();
        let mut wait = if playing {
            let draining_end = self.track.as_ref().is_some_and(|t| t.end_pushed);
            if let (Some(_), Some(output), Some(track)) =
                (&self.outgoing, &self.output, &self.track)
            {
                // Sleep until close to the marker, then report the handoff promptly.
                let left = output
                    .buffered_frames()
                    .saturating_sub(track.produced_frames as usize);
                let seconds = left as f64 / output.sample_rate as f64;
                Duration::from_secs_f64((seconds - 0.01).clamp(0.005, 0.15))
            } else if draining_end || self.crossfade.is_some() {
                // Crisp EOF and gapless/crossfade transition announcement.
                Duration::from_millis(40)
            } else if let Some(output) = self.output.as_ref() {
                let free = output.free_frames();
                if self
                    .track
                    .as_ref()
                    .is_some_and(|t| t.source_ended && !t.eof)
                {
                    let remaining = output.buffered_frames() as f64 / output.sample_rate as f64;
                    Duration::from_secs_f64((remaining - END_LEAD_SECONDS).clamp(0.01, 0.15))
                } else if free >= REFILL_FRAMES {
                    Duration::from_millis(15)
                } else {
                    let needed = REFILL_FRAMES - free;
                    let secs = needed as f64 / (output.sample_rate.max(8000) as f64);
                    Duration::from_secs_f64(secs.clamp(0.02, 0.15))
                }
            } else {
                Duration::from_millis(50)
            }
        } else if output_running {
            // Waiting for `IDLE_STREAM_TIMEOUT` after pause: sleep straight to the deadline.
            self.paused_at
                .map(|at| IDLE_STREAM_TIMEOUT.saturating_sub(now.duration_since(at)))
                .unwrap_or(Duration::ZERO)
                .clamp(Duration::from_millis(10), Duration::from_millis(500))
        } else {
            Duration::from_millis(250)
        };

        if let Some(retry_at) = self.output_retry_at {
            wait = wait.min(retry_at.saturating_duration_since(now).max(Duration::from_millis(10)));
        }
        if playing && self.output.is_some() && self.preferred_output_device.is_none() {
            let until_poll = DEVICE_POLL_INTERVAL.saturating_sub(now.duration_since(self.last_device_poll));
            wait = wait.min(until_poll.max(Duration::from_millis(10)));
        }
        wait
    }

    /// Rewind speculative decoding when a command targets the still-audible file.
    /// The queued decoder may already have fed the shared resampler.
    fn restore_audible(&mut self, keep_next: bool) -> bool {
        if let Some(previous) = self.outgoing.take() {
            if self.shared.token.load(Ordering::Acquire) != previous.token {
                return false;
            }
            self.next_track = self.track.replace(previous);
        } else if self
            .next_track
            .as_ref()
            .is_none_or(|next| next.pipeline.is_none())
        {
            return false;
        }
        if !keep_next {
            self.next_track = None;
        } else if let Some(next) = &mut self.next_track {
            next.pipeline = None;
            next.pending.clear();
            next.pending_offset = 0;
            next.produced_frames = 0;
            next.source_ended = false;
            next.eof = next.file.seek(0.0).is_err();
            next.end_pushed = false;
        }
        self.crossfade = None;
        true
    }

    fn handle(&mut self, command: Command) -> bool {
        match command {
            Command::Load {
                path,
                token,
                position,
                fallback_duration,
                cue_start,
                cue_end,
            } => self.load(path, token, position, fallback_duration, cue_start, cue_end),
            Command::LoadUrl {
                url,
                headers,
                extension,
                token,
                position,
                fallback_duration,
            } => self.load_url(&url, headers, extension.as_deref(), token, position, fallback_duration),
            Command::Play => self.play(),
            Command::Pause => {
                self.shared.playing.store(false, Ordering::Release);
                self.paused_at = Some(Instant::now());
            }
            Command::Seek(seconds) => {
                self.restore_audible(false);
                self.next_track = None;
                self.crossfade = None;
                if let Some(token) = self.track.as_ref().map(|track| track.token) {
                    let position = self.restart_at(seconds);
                    self.shared.emit(PlaybackEvent::Seeked { token, position });
                }
            }
            Command::SetRate { rate, preserve_pitch } => {
                let rate = if rate.is_finite() { rate.clamp(MIN_RATE, MAX_RATE) } else { 1.0 };
                if rate != self.rate || preserve_pitch != self.preserve_pitch {
                    self.restore_audible(true);
                    self.rate = rate;
                    self.preserve_pitch = preserve_pitch;
                    self.crossfade = None;
                    if let Some(next) = self.next_track.as_mut() {
                        next.pipeline = None;
                    }
                    if self.dop_mode_changed() {
                        let resume = self.consumed_position();
                        self.rebuild_output(Some(resume));
                    } else if self.track.is_some() {
                        let resume = self.consumed_position();
                        self.restart_at(resume);
                    }
                }
            }
            Command::SetOutputDevice(name) => {
                if self.preferred_output_device != name {
                    self.preferred_output_device = name;
                    let resume = self.track.as_ref().map(|_| self.consumed_position());
                    self.rebuild_output(resume);
                }
            }
            Command::SetAudiophileConfig(config) => {
                let prev = self.audiophile;
                if prev != config {
                    let restored = self.restore_audible(true);
                    self.audiophile = config;
                    // Turning DoP on or off only matters for a DSD track, and then it always
                    // reopens, so a DoP that failed before gets another try.
                    let dop_toggled_on_dsd = prev.dop != config.dop
                        && self
                            .track
                            .as_ref()
                            .is_some_and(|track| track.file.dop_sample_rate().is_some());
                    let hal_changed = prev.exclusive_mode != config.exclusive_mode
                        || prev.auto_sample_rate != config.auto_sample_rate
                        || dop_toggled_on_dsd;
                    let restore_rates = (prev.auto_sample_rate && !config.auto_sample_rate)
                        || (prev.dop && !config.dop && !config.auto_sample_rate);
                    if (hal_changed || self.dop_mode_changed()) && self.output.is_some() {
                        let resume = self.track.as_ref().map(|_| self.consumed_position());
                        self.output = None;
                        if restore_rates {
                            coreaudio_hal::restore_sample_rates();
                        }
                        self.rebuild_output(resume);
                    } else {
                        if restore_rates {
                            coreaudio_hal::restore_sample_rates();
                        }
                        if (restored || prev.resampler_quality != config.resampler_quality)
                            && self.track.is_some()
                        {
                            let resume = self.consumed_position();
                            self.restart_at(resume);
                        } else {
                            self.publish_signal_path();
                        }
                    }
                }
            }
            Command::SetAutoPauseOnDisconnect(enabled) => {
                self.auto_pause_on_disconnect = enabled;
            }
            Command::QueueNext {
                path,
                token,
                fallback_duration,
                cue_start,
                cue_end,
            } => {
                if self.restore_audible(false) {
                    self.restart_at(self.consumed_position());
                }
                self.queue_next(path, token, fallback_duration, cue_start, cue_end);
            }
            Command::ClearNext => {
                if self.restore_audible(false) {
                    self.restart_at(self.consumed_position());
                }
                self.next_track = None;
                self.crossfade = None;
            }
            Command::SetCrossfade(seconds) => {
                self.crossfade_seconds = seconds.clamp(0.0, 12.0);
                if self.crossfade_seconds <= 0.0 {
                    self.crossfade = None;
                }
            }
            Command::Unload => self.unload(),
            Command::Shutdown => return false,
        }
        true
    }

    fn consumed_position(&self) -> f64 {
        f64::from_bits(self.shared.consumed_bits.load(Ordering::Relaxed))
    }

    fn open_local_file(&self, path: &PathBuf) -> Result<(AudioFile, bool)> {
        if self.audiophile.memory_play {
            if let Ok(meta) = std::fs::metadata(path) {
                if meta.len() <= MAX_MEMORY_PLAY_BYTES {
                    if let Ok(bytes) = std::fs::read(path) {
                        let ext = path.extension().and_then(|e| e.to_str());
                        if let Ok(file) = AudioFile::open_bytes(bytes, ext) {
                            return Ok((file, true));
                        }
                    }
                }
            }
        }
        Ok((AudioFile::open(path)?, false))
    }

    fn load(
        &mut self,
        path: PathBuf,
        token: u64,
        position: f64,
        fallback_duration: Option<f64>,
        cue_start: Option<f64>,
        cue_end: Option<f64>,
    ) {
        self.prepare_for_load();
        let (mut file, memory_buffered) = match self.open_local_file(&path) {
            Ok(opened) => opened,
            Err(error) => return self.fail_load(token, error),
        };
        if cue_start.is_some() || cue_end.is_some() {
            file.set_cue_bounds(cue_start, cue_end);
        }
        self.finish_load(file, memory_buffered, token, position, fallback_duration);
    }

    fn load_url(
        &mut self,
        url: &str,
        headers: Vec<(String, String)>,
        extension: Option<&str>,
        token: u64,
        position: f64,
        fallback_duration: Option<f64>,
    ) {
        self.prepare_for_load();
        let file = match AudioFile::open_url(url, headers, extension) {
            Ok(file) => file,
            Err(error) => return self.fail_load(token, error),
        };
        self.finish_load(file, false, token, position, fallback_duration);
    }

    fn prepare_for_load(&mut self) {
        self.shared.playing.store(false, Ordering::Release);
        self.paused_at = Some(Instant::now());
        self.track = None;
        self.outgoing = None;
        self.shared.track_ended.store(false, Ordering::Relaxed);
        self.flush_output();
    }

    fn finish_load(
        &mut self,
        mut file: AudioFile,
        memory_buffered: bool,
        token: u64,
        position: f64,
        fallback_duration: Option<f64>,
    ) {
        let dop = self.dop_for_output(&file);
        file.set_dop(dop);
        let desired_rate = file.sample_rate;
        let needs_rate_switch = self.output.as_ref().is_some_and(|out| {
            Self::needs_output_reopen(
                out.dop,
                out.sample_rate,
                out.can_switch_sample_rate(),
                dop,
                desired_rate,
                self.audiophile.auto_sample_rate,
            )
        });
        let duration = file
            .duration
            .or(fallback_duration)
            .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
            .unwrap_or(0.0);
        let channels = file.channels;
        self.track = Some(Track {
            token,
            file,
            duration,
            memory_buffered,
            pipeline: None,
            pending: Vec::new(),
            pending_offset: 0,
            source_ended: false,
            eof: false,
            end_pushed: false,
            segment_start: 0.0,
            produced_frames: 0,
            decoded: Vec::new(),
            stereo: Vec::new(),
        });
        if self.output.is_none() || needs_rate_switch {
            // Release any existing output/hog guard before switching hardware sample rates.
            self.output = None;
            match self.open_output_for_track() {
                Ok(output) => self.output = Some(output),
                Err(error) => return self.fail_load(token, error),
            }
        }
        let sample_rate = self.track.as_ref().map_or(desired_rate, |track| track.file.sample_rate);
        self.next_track = None;
        self.crossfade = None;
        self.shared.token.store(token, Ordering::Relaxed);
        self.shared.duration_bits.store(duration.to_bits(), Ordering::Relaxed);
        self.restart_at(position);
        self.publish_signal_path();
        if self.track.is_some() {
            self.shared.emit(PlaybackEvent::Loaded { token, duration, sample_rate, channels });
        }
    }

    fn queue_next(
        &mut self,
        path: PathBuf,
        token: u64,
        fallback_duration: Option<f64>,
        cue_start: Option<f64>,
        cue_end: Option<f64>,
    ) {
        self.crossfade = None;
        let Ok((mut file, memory_buffered)) = self.open_local_file(&path) else {
            self.next_track = None;
            return;
        };
        if cue_start.is_some() || cue_end.is_some() {
            file.set_cue_bounds(cue_start, cue_end);
        }
        // Gapless only within one mode: a switch between DoP and PCM, or between DoP rates,
        // reopens the output when the track starts. If DoP already fell back to PCM on this
        // output, keep the next DSD track in PCM so DSD albums still play gapless.
        file.set_dop(self.dop_for_output(&file));
        if self.output.as_ref().is_some_and(|out| {
            out.dop != file.is_dop() || (out.dop && out.sample_rate != file.sample_rate)
        }) {
            self.next_track = None;
            return;
        }
        // When Auto Sample-Rate Switching is enabled and the next track has a different sample rate,
        // let the track end cleanly so `finish_load` can switch the DAC hardware clock natively.
        if self.audiophile.auto_sample_rate
            && self.output.as_ref().is_some_and(|out| {
                out.can_switch_sample_rate() && out.sample_rate != file.sample_rate
            })
        {
            self.next_track = None;
            return;
        }
        let duration = file
            .duration
            .or(fallback_duration)
            .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
            .unwrap_or(0.0);
        self.next_track = Some(Track {
            token,
            file,
            duration,
            memory_buffered,
            pipeline: None,
            pending: Vec::new(),
            pending_offset: 0,
            source_ended: false,
            eof: false,
            end_pushed: false,
            segment_start: 0.0,
            produced_frames: 0,
            decoded: Vec::new(),
            stereo: Vec::new(),
        });
    }

    fn build_next_pipeline(&self, file_rate: u32, output_rate: u32) -> Result<Pipeline> {
        let rate = self.rate;
        let stretching = self.preserve_pitch && (rate - 1.0).abs() > 1e-6;
        let resample_ratio = if stretching {
            output_rate as f64 / file_rate as f64
        } else {
            output_rate as f64 / (file_rate as f64 * rate)
        };
        let resampler = StreamResampler::with_ratio_quality(
            resample_ratio,
            CHANNELS,
            1.0,
            self.audiophile.resampler_quality,
        )?;
        let stretch = if stretching {
            let s = Stretch::preset_default(CHANNELS as u32, output_rate);
            Some(StretchStage {
                discard: s.output_latency(),
                preroll: vec![0.0; s.input_latency() * CHANNELS],
                preroll_needed: 0,
                stretch: s,
                rate,
                fraction: 0.0,
                output: Vec::new(),
            })
        } else {
            None
        };
        Ok(Pipeline {
            resampler,
            stretch,
            seconds_per_frame: rate / output_rate as f64,
            scratch: Vec::new(),
        })
    }

    fn publish_signal_path(&self) {
        let mut path = self.shared.signal_path.lock();
        if let Some(track) = &self.track {
            path.source_sample_rate = track.file.sample_rate;
            path.source_bit_depth = track.file.bits_per_sample;
            path.source_channels = track.file.channels;
            path.is_dsd = track.file.is_dsd;
            path.dsd_rate_label = track.file.dsd_rate_label.map(str::to_string);
            path.memory_buffered = track.memory_buffered;
            path.resampler_active = track
                .pipeline
                .as_ref()
                .is_some_and(|p| !p.resampler.is_bypassed());
        } else {
            path.source_sample_rate = 0;
            path.source_bit_depth = None;
            path.source_channels = 0;
            path.is_dsd = false;
            path.dsd_rate_label = None;
            path.memory_buffered = false;
            path.resampler_active = false;
        }
        path.resampler_quality = self.audiophile.resampler_quality;
        path.rate_changed = (self.rate - 1.0).abs() > 1e-6;
        path.crossfade_active = self.crossfade.is_some();
        if let Some(out) = &self.output {
            let hal = &out.hal_status;
            path.output_device = out.device_name.clone();
            path.output_sample_rate = out.sample_rate;
            path.output_transport = hal.transport;
            path.exclusive_mode = hal.exclusive_active;
            path.exclusive_blocked = hal.exclusive_blocked;
            path.integer_mode = hal.integer_mode;
            path.dop_active = out.dop;
            path.output_bit_depth = hal.bit_depth;
            path.float_output = hal.float_output;
            path.os_processing = hal.os_processing;
        } else {
            path.exclusive_mode = false;
            path.exclusive_blocked = false;
            path.integer_mode = false;
            path.dop_active = false;
            path.output_bit_depth = None;
            path.float_output = false;
            path.os_processing = false;
        }
    }

    fn fail_load(&mut self, token: u64, error: CoreError) {
        self.track = None;
        self.outgoing = None;
        self.next_track = None;
        self.crossfade = None;
        self.shared.token.store(0, Ordering::Relaxed);
        self.shared.emit(PlaybackEvent::LoadFailed {
            token,
            code: error.code().into(),
            message: error.to_string(),
        });
    }

    fn unload(&mut self) {
        self.shared.playing.store(false, Ordering::Release);
        self.track = None;
        self.outgoing = None;
        self.next_track = None;
        self.crossfade = None;
        self.shared.token.store(0, Ordering::Relaxed);
        self.shared.duration_bits.store(0f64.to_bits(), Ordering::Relaxed);
        self.shared.track_ended.store(false, Ordering::Relaxed);
        self.shared.set_position(0.0);
        self.flush_output();
        if self.audiophile.exclusive_mode {
            self.output = None;
            coreaudio_hal::restore_sample_rates();
        }
        self.publish_signal_path();
        self.paused_at = Some(Instant::now());
    }

    /// Drops queued audio without starting a new run (nothing plays until the next marker).
    fn flush_output(&mut self) {
        if let Some(output) = self.output.as_mut() {
            self.shared.flush_before.store(output.written, Ordering::Release);
            self.shared.generation.fetch_add(1, Ordering::AcqRel);
        }
    }

    fn play(&mut self) {
        if self.track.is_none() {
            return;
        }
        if self.shared.track_ended.load(Ordering::Relaxed) {
            // Like a media element, play() after the end starts over.
            self.restart_at(0.0);
        }
        self.shared.playing.store(true, Ordering::Release);
        self.paused_at = None;
        if self.shared.stream_failed.load(Ordering::Acquire) {
            let resume = Some(self.consumed_position());
            self.rebuild_output(resume);
            return;
        }
        if let Some(output) = self.output.as_mut() {
            if let Err(error) = output.set_running(true) {
                self.shared.emit(PlaybackEvent::Error {
                    token: self.track.as_ref().map(|track| track.token).unwrap_or(0),
                    code: "EOUTPUT".into(),
                    message: error.to_string(),
                });
            }
        }
    }

    /// Repositions the loaded track, rebuilds the conversion pipeline for the current output and
    /// rate, and flushes the ring. Returns the position playback continues from.
    fn restart_at(&mut self, seconds: f64) -> f64 {
        let Some(output_rate) = self.output.as_ref().map(|output| output.sample_rate) else {
            return 0.0;
        };
        let Some(track) = self.track.as_mut() else { return 0.0 };
        let mut target = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
        if track.duration > 0.0 {
            target = target.min(track.duration);
        }
        self.shared.track_ended.store(false, Ordering::Relaxed);

        let rate = self.rate;
        let stretching = self.preserve_pitch && (rate - 1.0).abs() > 1e-6;
        let mut stretch = if stretching {
            Some(Stretch::preset_default(CHANNELS as u32, output_rate))
        } else {
            None
        };
        let preroll_frames = stretch.as_ref().map(|stretch| stretch.input_latency()).unwrap_or(0);
        let preroll_seconds = preroll_frames as f64 / output_rate as f64;
        let decode_from = (target - preroll_seconds).max(0.0);

        let mut seek_failed = false;
        let actual = match track.file.seek(decode_from) {
            Ok(actual) => actual,
            Err(error) => {
                seek_failed = true;
                let token = track.token;
                self.shared.emit(PlaybackEvent::Error {
                    token,
                    code: error.code().into(),
                    message: error.to_string(),
                });
                decode_from
            }
        };
        let resample_ratio = if stretching {
            output_rate as f64 / track.file.sample_rate as f64
        } else {
            output_rate as f64 / (track.file.sample_rate as f64 * rate)
        };
        let resampler = match StreamResampler::with_ratio_quality(
            resample_ratio,
            CHANNELS,
            1.0,
            self.audiophile.resampler_quality,
        ) {
            Ok(resampler) => resampler,
            Err(error) => {
                let token = track.token;
                self.shared.emit(PlaybackEvent::Error {
                    token,
                    code: error.code().into(),
                    message: error.to_string(),
                });
                return target;
            }
        };
        let mut segment_start = actual;
        let stretch = stretch.take().map(|stretch| {
            let from_audio = (((target - actual).max(0.0)) * output_rate as f64).round() as usize;
            let from_audio = from_audio.min(preroll_frames);
            let padding = preroll_frames - from_audio;
            segment_start = actual + from_audio as f64 / output_rate as f64;
            StretchStage {
                discard: stretch.output_latency(),
                stretch,
                rate,
                preroll: vec![0.0; padding * CHANNELS],
                preroll_needed: from_audio,
                fraction: 0.0,
                output: Vec::new(),
            }
        });
        let seconds_per_frame = rate / output_rate as f64;
        track.pipeline = Some(Pipeline {
            resampler,
            stretch,
            seconds_per_frame,
            scratch: Vec::new(),
        });
        track.pending.clear();
        track.pending_offset = 0;
        // A failed seek ends the track at the requested position rather than playing from 0.
        track.source_ended = false;
        track.eof = seek_failed;
        track.end_pushed = false;
        track.segment_start = segment_start;
        track.produced_frames = 0;

        let restarted = self
            .output
            .as_mut()
            .map(|output| output.restart(&self.shared, segment_start, seconds_per_frame))
            .unwrap_or(false);
        if !restarted {
            // Marker ring full (many seeks while the device was idle): start a fresh stream.
            self.rebuild_output(Some(segment_start));
            return segment_start;
        }
        self.shared.set_position(segment_start);
        segment_start
    }

    fn wants_to_produce(&self) -> bool {
        let (Some(output), Some(track)) = (self.output.as_ref(), self.track.as_ref()) else {
            return false;
        };
        if track.end_pushed {
            return false;
        }
        let pending = track.pending.len() - track.pending_offset;
        if pending > 0 {
            return output.free_frames() > 0;
        }
        if track.source_ended && !track.eof {
            // A short song may be decoded in full before it even becomes audible.
            // Give the UI time to queue its successor before committing an end marker.
            return self.next_track.is_some()
                || output.buffered_frames()
                    <= (output.sample_rate as f64 * END_LEAD_SECONDS) as usize;
        }
        // Decode in batches. A full marker ring must drain before a handoff.
        if track.eof {
            return output.markers.slots() > 0;
        }
        output.free_frames() >= REFILL_FRAMES
    }

    fn produce(&mut self) {
        // Equal-power crossfade when approaching the end of the current track with a queued next.
        let dop = self.output.as_ref().is_some_and(|out| out.dop);
        // A very short incoming track would run out of samples before the mix
        // completes. Let it play in full via the normal gapless path.
        if self.crossfade_seconds > 0.0
            && !dop
            && self.next_track.as_ref().is_some_and(|next| {
                self.crossfade.is_some() || next.duration > self.crossfade_seconds * self.rate
            })
        {
            let should_crossfade = self.crossfade.is_some()
                || self.track.as_ref().is_some_and(|t| {
                    t.duration > self.crossfade_seconds * 1.5
                        && t.end_position() >= t.duration - self.crossfade_seconds
                });
            if should_crossfade {
                self.produce_crossfade();
                return;
            }
        }
        let Some(output_rate) = self.output.as_ref().map(|o| o.sample_rate) else {
            return;
        };
        let (Some(output), Some(track)) = (self.output.as_mut(), self.track.as_mut()) else {
            return;
        };
        if track.pending_offset < track.pending.len() {
            let pushed = output.write(&track.pending[track.pending_offset..]);
            track.pending_offset += pushed;
            track.produced_frames += (pushed / CHANNELS) as u64;
            if track.pending_offset >= track.pending.len() {
                track.pending.clear();
                track.pending_offset = 0;
            }
            return;
        }
        if track.source_ended && !track.eof {
            track.finish_segment(self.next_track.as_mut());
            return;
        }
        if track.eof {
            // Pure gapless handoff when a pre-opened next track is ready.
            if let Some(mut next) = self.next_track.take() {
                if next.pipeline.is_none() {
                    if let Ok(next_pipe) = self.build_next_pipeline(next.file.sample_rate, output_rate)
                    {
                        next.pipeline = Some(next_pipe);
                    }
                }
                if let Some(next_spf) = next.pipeline.as_ref().map(|p| p.seconds_per_frame) {
                    if let Some(out) = self.output.as_mut() {
                        if out.push_transition(0.0, next_spf, next.token, next.duration) {
                            self.outgoing = self.track.replace(next);
                            return;
                        }
                    }
                }
                // Keep the prepared decoder if the marker ring was temporarily full.
                if next.pipeline.is_some() {
                    self.next_track = Some(next);
                    return;
                }
            }
            let (Some(output), Some(track)) = (self.output.as_mut(), self.track.as_mut()) else {
                return;
            };
            let Some(pipeline) = track.pipeline.as_ref() else { return };
            let end = track.segment_start + track.produced_frames as f64 * pipeline.seconds_per_frame;
            if output.push_end(end, pipeline.seconds_per_frame) {
                track.end_pushed = true;
                if track.duration <= 0.0 || (end - track.duration).abs() > 0.1 {
                    track.duration = end;
                    self.shared.duration_bits.store(end.to_bits(), Ordering::Relaxed);
                    self.shared.emit(PlaybackEvent::DurationChange { token: track.token, duration: end });
                }
            }
            return;
        }
        let Some(pipeline) = track.pipeline.as_mut() else { return };
        match track.file.next_chunk(&mut track.decoded) {
            Ok(Some(_frames)) => {
                to_stereo(&track.decoded, track.file.channels, &mut track.stereo);
                if let Err(error) = pipeline.process(&track.stereo, &mut track.pending) {
                    self.shared.emit(PlaybackEvent::Error {
                        token: track.token,
                        code: error.code().into(),
                        message: error.to_string(),
                    });
                    track.eof = true;
                }
            }
            Ok(None) => track.source_ended = true,
            Err(_) => {
                // A file that stops decoding part-way ends there, as it would in a browser.
                let _ = pipeline.finish(&mut track.pending);
                track.eof = true;
            }
        }
    }

    fn produce_crossfade(&mut self) {
        let Some(output_rate) = self.output.as_ref().map(|o| o.sample_rate) else {
            return;
        };
        if self.crossfade.is_none() {
            let need_pipe = self
                .next_track
                .as_ref()
                .filter(|n| n.pipeline.is_none())
                .map(|n| n.file.sample_rate);
            if let Some(next_rate) = need_pipe {
                match self.build_next_pipeline(next_rate, output_rate) {
                    Ok(pipe) => {
                        if let Some(next) = self.next_track.as_mut() {
                            next.pipeline = Some(pipe);
                        }
                    }
                    Err(_) => {
                        self.next_track = None;
                        return;
                    }
                }
            }
            let total = (self.crossfade_seconds * output_rate as f64).round().max(1.0) as u64;
            self.crossfade = Some(Crossfade { total_frames: total, done_frames: 0 });
            self.publish_signal_path();
        }

        let (Some(track), Some(next)) = (self.track.as_mut(), self.next_track.as_mut()) else {
            self.crossfade = None;
            return;
        };
        fill_pending(track);
        fill_pending(next);

        let avail_out = (track.pending.len() - track.pending_offset) / CHANNELS;
        let avail_in = (next.pending.len() - next.pending_offset) / CHANNELS;
        let Some(output) = self.output.as_mut() else { return };
        let free = output.free_frames();
        let Some(xf) = self.crossfade.as_mut() else { return };
        let remaining = (xf.total_frames.saturating_sub(xf.done_frames)) as usize;
        let frames = avail_out.min(avail_in).min(free).min(remaining);

        if frames > 0 {
            self.crossfade_mix.clear();
            self.crossfade_mix.reserve(frames * CHANNELS);
            for i in 0..frames {
                let frac = ((xf.done_frames + i as u64) as f64 / xf.total_frames as f64)
                    .clamp(0.0, 1.0);
                let angle = frac * std::f64::consts::FRAC_PI_2;
                let g_out = angle.cos() as f32;
                let g_in = angle.sin() as f32;
                let o = track.pending_offset + i * CHANNELS;
                let n = next.pending_offset + i * CHANNELS;
                self.crossfade_mix
                    .push(track.pending[o] * g_out + next.pending[n] * g_in);
                self.crossfade_mix
                    .push(track.pending[o + 1] * g_out + next.pending[n + 1] * g_in);
            }
            let pushed = output.write(&self.crossfade_mix);
            let pushed_frames = pushed / CHANNELS;
            track.pending_offset += pushed;
            track.produced_frames += pushed_frames as u64;
            next.pending_offset += pushed;
            next.produced_frames += pushed_frames as u64;
            xf.done_frames += pushed_frames as u64;
            if track.pending_offset >= track.pending.len() {
                track.pending.clear();
                track.pending_offset = 0;
            }
            if next.pending_offset >= next.pending.len() {
                next.pending.clear();
                next.pending_offset = 0;
            }
        }

        let fade_done = xf.done_frames >= xf.total_frames
            || (next.eof && next.pending_offset >= next.pending.len())
            || (track.eof && track.pending_offset >= track.pending.len());
        if fade_done {
            let next_pos = next.end_position();
            let next_spf = next
                .pipeline
                .as_ref()
                .map(|p| p.seconds_per_frame)
                .unwrap_or(1.0 / output_rate as f64);
            let next_token = next.token;
            let next_dur = next.duration;
            if output.push_transition(next_pos, next_spf, next_token, next_dur) {
                self.crossfade = None;
                self.outgoing = std::mem::replace(&mut self.track, self.next_track.take());
            }
        }
    }

    fn housekeeping(&mut self) {
        let now = Instant::now();
        let transitioned = self.shared.transition_pending.swap(0, Ordering::AcqRel);
        if transitioned != 0 && self.track.as_ref().is_some_and(|t| t.token == transitioned) {
            self.outgoing = None;
            self.publish_signal_path();
            let duration = f64::from_bits(self.shared.duration_bits.load(Ordering::Relaxed));
            self.shared.emit(PlaybackEvent::Transitioned { token: transitioned, duration });
        }
        if self.shared.ended.swap(false, Ordering::AcqRel) {
            if let Some(track) = self.track.as_ref() {
                if track.end_pushed {
                    self.shared.playing.store(false, Ordering::Release);
                    self.shared.track_ended.store(true, Ordering::Relaxed);
                    self.paused_at = Some(now);
                    let position = track.end_position();
                    self.shared.set_position(position);
                    self.shared.emit(PlaybackEvent::Ended { token: track.token, position });
                }
            }
        }

        let mut playing = self.shared.playing.load(Ordering::Relaxed);
        if self.shared.stream_failed.load(Ordering::Acquire) {
            if playing && self.auto_pause_on_disconnect {
                if let Some(prev_name) = self.output.as_ref().and_then(|out| {
                    is_private_output(&out.device_name, &out.hal_status)
                        .then(|| out.device_name.clone())
                }) {
                    // If the active external device disappeared, pause before falling back to speakers.
                    let still_present = self.host.output_devices().ok().is_some_and(|mut devs| {
                        devs.any(|d| d.description().is_ok_and(|desc| desc.name() == prev_name))
                    });
                    if !still_present {
                        playing = false;
                        self.shared.playing.store(false, Ordering::Release);
                        self.paused_at = Some(now);
                        self.shared
                            .emit(PlaybackEvent::OutputDisconnected { device: prev_name });
                    }
                }
            }
            let resume = self.track.as_ref().map(|_| self.consumed_position());
            self.rebuild_output(resume);
        } else if playing
            && self.output.is_some()
            && self.preferred_output_device.is_none()
            && now.duration_since(self.last_device_poll) >= DEVICE_POLL_INTERVAL
        {
            self.last_device_poll = now;
            // On Linux, ALSA's `default` PCM is routed dynamically by PipeWire/PulseAudio,
            // and polling `default_output_device()` re-enumerates ALSA hints on every tick.
            #[cfg(not(target_os = "linux"))]
            {
                let current = self.output.as_ref().and_then(|output| output.device_id.clone());
                let default_device = self.host.default_output_device();
                let default_id = default_device.as_ref().and_then(|device| device.id().ok());
                if default_id.is_some() && default_id != current {
                    let next_name = default_device
                        .as_ref()
                        .and_then(|d| d.description().ok())
                        .map(|desc| desc.name().to_string())
                        .unwrap_or_default();
                    if self.auto_pause_on_disconnect {
                        let disconnected = self.output.as_ref().and_then(|out| {
                            should_pause_on_switch(&out.device_name, &out.hal_status, &next_name)
                                .then(|| out.device_name.clone())
                        });
                        if let Some(device) = disconnected {
                            playing = false;
                            self.shared.playing.store(false, Ordering::Release);
                            self.paused_at = Some(now);
                            self.shared
                                .emit(PlaybackEvent::OutputDisconnected { device });
                        }
                    }
                    let resume = self.track.as_ref().map(|_| self.consumed_position());
                    self.rebuild_output(resume);
                }
            }
        } else if self.output.is_none()
            && self.track.is_some()
            && self.output_retry_at.map(|at| now >= at).unwrap_or(true)
        {
            let resume = Some(self.consumed_position());
            self.rebuild_output(resume);
        }

        if let Some(output) = self.output.as_mut() {
            if playing {
                if !output.running {
                    let _ = output.set_running(true);
                }
            } else if output.running {
                let idle = self.paused_at.map(|at| now.duration_since(at) >= IDLE_STREAM_TIMEOUT);
                if idle.unwrap_or(true) {
                    let _ = output.set_running(false);
                    // Release Exclusive / Hog Mode when paused idle so other macOS apps can use the DAC.
                    if self.audiophile.exclusive_mode {
                        self.output = None;
                        coreaudio_hal::restore_sample_rates();
                        self.publish_signal_path();
                    }
                }
            }
        }
        if playing && self.output.is_none() && self.track.is_some() {
            let resume = Some(self.consumed_position());
            self.rebuild_output(resume);
        }
    }

    fn rebuild_output(&mut self, resume_at: Option<f64>) {
        self.restore_audible(true);
        self.output = None;
        match self.open_output_for_track() {
            Ok(output) => {
                self.output = Some(output);
                self.output_retry_at = None;
                self.last_device_poll = Instant::now();
                if let Some(position) = resume_at {
                    if self.track.is_some() {
                        self.restart_at(position);
                    }
                }
                self.publish_signal_path();
                if self.shared.playing.load(Ordering::Relaxed) {
                    if let Some(output) = self.output.as_mut() {
                        let _ = output.set_running(true);
                    }
                }
            }
            Err(error) => {
                self.output_retry_at = Some(Instant::now() + OUTPUT_RETRY_INTERVAL);
                self.shared.emit(PlaybackEvent::OutputFailed { message: error.to_string() });
            }
        }
    }
}

/// Downmixes or upmixes interleaved audio to stereo using Web Audio's speaker rules.
fn fill_pending(track: &mut Track) {
    if track.pending_offset < track.pending.len() || track.eof {
        return;
    }
    let Some(pipeline) = track.pipeline.as_mut() else {
        return;
    };
    match track.file.next_chunk(&mut track.decoded) {
        Ok(Some(_)) => {
            to_stereo(&track.decoded, track.file.channels, &mut track.stereo);
            if pipeline.process(&track.stereo, &mut track.pending).is_err() {
                track.eof = true;
            }
        }
        Ok(None) | Err(_) => {
            let _ = pipeline.finish(&mut track.pending);
            track.eof = true;
        }
    }
}

fn to_stereo(input: &[f32], channels: usize, out: &mut Vec<f32>) {
    out.clear();
    let channels = channels.max(1);
    let frames = input.len() / channels;
    out.reserve(frames * CHANNELS);
    match channels {
        1 => {
            for &sample in input {
                out.push(sample);
                out.push(sample);
            }
        }
        2 => out.extend_from_slice(&input[..frames * 2]),
        4 => {
            for frame in input.as_chunks::<4>().0 {
                out.push(0.5 * (frame[0] + frame[2]));
                out.push(0.5 * (frame[1] + frame[3]));
            }
        }
        6 => {
            const HALF_POWER: f32 = std::f32::consts::FRAC_1_SQRT_2;
            for frame in input.as_chunks::<6>().0 {
                out.push(frame[0] + HALF_POWER * (frame[2] + frame[4]));
                out.push(frame[1] + HALF_POWER * (frame[2] + frame[5]));
            }
        }
        _ => {
            for frame in input.chunks_exact(channels) {
                out.push(frame[0]);
                out.push(frame[1]);
            }
        }
    }
}

/// True when an output is a private or removable listening device (Bluetooth/AirPods, wired
/// headphones, AirPlay, or an external DAC) rather than built-in speakers.
fn is_private_output(device_name: &str, hal: &HalStatus) -> bool {
    if hal.os_processing || is_speaker_name(device_name) {
        return false;
    }
    matches!(
        hal.transport,
        coreaudio_hal::TransportKind::Bluetooth
            | coreaudio_hal::TransportKind::AirPlay
            | coreaudio_hal::TransportKind::DirectHardware
    ) || is_headphone_name(device_name)
}

fn is_speaker_name(name: &str) -> bool {
    name.to_ascii_lowercase().contains("speaker")
}

fn is_headphone_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["headphone", "earphone", "airpod", "earpod", "headset", "buds"]
        .iter()
        .any(|needle| lower.contains(needle))
}

/// Pauses playback when macOS falls back from headphones/AirPods/external DAC onto built-in
/// speakers, while letting you plug headphones IN seamlessly while speakers are playing.
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn should_pause_on_switch(prev_name: &str, prev_hal: &HalStatus, next_name: &str) -> bool {
    is_private_output(prev_name, prev_hal) && is_speaker_name(next_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_mapping_follows_web_audio() {
        let mut out = Vec::new();
        to_stereo(&[0.5, -0.5], 1, &mut out);
        assert_eq!(out, vec![0.5, 0.5, -0.5, -0.5]);
        to_stereo(&[1.0, 0.0, 1.0, 0.0, 0.0, 0.0], 6, &mut out);
        assert!((out[0] - (1.0 + std::f32::consts::FRAC_1_SQRT_2)).abs() < 1e-6);
        assert!((out[1] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    }

    #[test]
    fn pauses_when_headphones_or_dac_fall_back_to_speakers() {
        let bt = HalStatus {
            transport: coreaudio_hal::TransportKind::Bluetooth,
            ..HalStatus::default()
        };
        let dac = HalStatus {
            transport: coreaudio_hal::TransportKind::DirectHardware,
            ..HalStatus::default()
        };
        let speakers = HalStatus {
            transport: coreaudio_hal::TransportKind::DirectHardware,
            os_processing: true,
            ..HalStatus::default()
        };
        assert!(should_pause_on_switch("AirPods Pro", &bt, "MacBook Pro Speakers"));
        assert!(should_pause_on_switch("Topping DX3 Pro+", &dac, "MacBook Pro Speakers"));
        // Plugging AirPods in while speakers are playing should NOT pause.
        assert!(!should_pause_on_switch("MacBook Pro Speakers", &speakers, "AirPods Pro"));
        // Switching from AirPods directly to a USB DAC should NOT pause.
        assert!(!should_pause_on_switch("AirPods Pro", &bt, "Topping DX3 Pro+"));
    }
}
