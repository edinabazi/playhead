//! Dedicated Windows WASAPI Exclusive event-driven render stream.
//!
//! `cpal` opens Windows audio endpoints in Shared mode (`AUDCLNT_SHAREMODE_SHARED`), where the OS
//! mixer locks the DAC to the system control panel rate. To support bit-perfect exclusive access,
//! per-track sample-rate switching, and DSD over PCM (DoP) on Windows, this module opens an
//! event-driven `AUDCLNT_SHAREMODE_EXCLUSIVE` `IAudioClient` directly on a real-time audio thread.
//!
//! All COM objects (`IMMDevice`, `IAudioClient`, `IAudioRenderClient`) are created, used, and
//! dropped on that single worker thread so there is zero cross-apartment COM traffic, and `Drop`
//! joins the thread synchronously so the DAC is guaranteed released before reopening at a new
//! sample rate.

use std::mem;
use std::slice;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use crossbeam_channel::{bounded, unbounded, Receiver, Sender};
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Media::Audio::{
    IAudioClient, IAudioRenderClient, IMMDevice, AUDCLNT_BUFFERFLAGS_SILENT,
    AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED, AUDCLNT_E_BUFFER_TOO_LARGE, AUDCLNT_E_DEVICE_IN_USE,
    AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED, AUDCLNT_SHAREMODE_EXCLUSIVE,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVEFORMATEXTENSIBLE_0,
    WAVE_FORMAT_PCM,
};
use windows::Win32::Media::KernelStreaming::{
    KSAUDIO_SPEAKER_DIRECTOUT, KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE,
};
use windows::Win32::System::Com::{CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW, SetEvent,
    WaitForMultipleObjects,
};

use crate::coreaudio_hal::{windows as win_hal, HalStatus};
use crate::dsp::TpdfDither;

use super::dop::DopStamp;
use super::wasapi_format::{candidate_rates, write_pcm_bytes, ExclusivePcmFormat};
use super::{
    CallbackState, DspChain, Marker, Shared, CHANNELS, MARKER_CAPACITY, RING_SECONDS,
    TRANSPORT_FADE_SECONDS,
};

/// Stereo speaker mask (`SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT`), preferred by most Windows
/// USB Audio 2.0 and HD Audio drivers in exclusive mode.
const SPEAKER_STEREO: u32 = 0x3;

/// How long a started stream may go without a buffer event before it counts as dead. A healthy
/// stream signals every period (milliseconds); an unplugged or invalidated endpoint just stops
/// signalling, with no error to read.
const WAIT_TIMEOUT_MS: u32 = 2_000;

/// Why WASAPI Exclusive could not be opened on the target endpoint.
pub(super) enum ExclusiveOpenError {
    /// Bluetooth or virtual endpoint: intentionally kept in shared mode.
    NotDirectHardware,
    /// Another application currently holds exclusive access (`AUDCLNT_E_DEVICE_IN_USE`).
    Busy,
    /// The endpoint refused exclusive mode or none of the required formats/rates were accepted.
    Unavailable(String),
}

enum StreamCmd {
    Play,
    Pause,
    Terminate,
}

/// Thread-safe wrapper around a Windows Event `HANDLE` (Windows events are safe to signal via
/// `SetEvent` from any thread).
#[derive(Clone, Copy)]
struct EventHandle(HANDLE);

unsafe impl Send for EventHandle {}
unsafe impl Sync for EventHandle {}

pub(super) struct WasapiExclusiveStream {
    thread: Option<JoinHandle<()>>,
    commands: Sender<StreamCmd>,
    wake_event: EventHandle,
}

impl WasapiExclusiveStream {
    pub(super) fn play(&self) -> Result<(), String> {
        self.send(StreamCmd::Play)
    }

    pub(super) fn pause(&self) -> Result<(), String> {
        self.send(StreamCmd::Pause)
    }

    fn send(&self, cmd: StreamCmd) -> Result<(), String> {
        self.commands
            .send(cmd)
            .map_err(|_| "WASAPI exclusive stream thread exited".to_string())?;
        unsafe {
            let _ = SetEvent(self.wake_event.0);
        }
        Ok(())
    }
}

impl Drop for WasapiExclusiveStream {
    fn drop(&mut self) {
        let _ = self.commands.send(StreamCmd::Terminate);
        unsafe {
            let _ = SetEvent(self.wake_event.0);
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        unsafe {
            let _ = CloseHandle(self.wake_event.0);
        }
    }
}

pub(super) struct OpenedExclusive {
    pub(super) stream: WasapiExclusiveStream,
    pub(super) samples: rtrb::Producer<f32>,
    pub(super) markers: rtrb::Producer<Marker>,
    pub(super) sample_rate: u32,
    pub(super) channels: usize,
    pub(super) device_name: String,
    pub(super) hal_status: HalStatus,
}

struct WorkerReady {
    samples: rtrb::Producer<f32>,
    markers: rtrb::Producer<Marker>,
    sample_rate: u32,
    channels: usize,
    device_name: String,
    hal_status: HalStatus,
}

/// Opens a WASAPI Exclusive event-driven audio stream on a dedicated pro-audio worker thread.
pub(super) fn open(
    shared: &Arc<Shared>,
    preferred: Option<&str>,
    source_rate: Option<u32>,
    auto_sample_rate: bool,
    dop: bool,
) -> Result<OpenedExclusive, ExclusiveOpenError> {
    let wake_handle = unsafe { CreateEventW(None, false, false, None) }
        .map_err(|e| ExclusiveOpenError::Unavailable(format!("CreateEventW failed: {e}")))?;
    let wake_event = EventHandle(wake_handle);

    let (cmd_tx, cmd_rx) = unbounded::<StreamCmd>();
    let (ready_tx, ready_rx) = bounded::<Result<WorkerReady, ExclusiveOpenError>>(1);

    let shared_clone = shared.clone();
    let preferred_owned = preferred.map(str::to_string);

    let thread = match thread::Builder::new()
        .name("playhead-wasapi".into())
        .spawn(move || {
            worker_main(
                shared_clone,
                preferred_owned.as_deref(),
                source_rate,
                auto_sample_rate,
                dop,
                wake_event,
                cmd_rx,
                ready_tx,
            );
        }) {
        Ok(handle) => handle,
        Err(error) => {
            unsafe {
                let _ = CloseHandle(wake_event.0);
            }
            return Err(ExclusiveOpenError::Unavailable(error.to_string()));
        }
    };

    match ready_rx.recv() {
        Ok(Ok(ready)) => Ok(OpenedExclusive {
            stream: WasapiExclusiveStream {
                thread: Some(thread),
                commands: cmd_tx,
                wake_event,
            },
            samples: ready.samples,
            markers: ready.markers,
            sample_rate: ready.sample_rate,
            channels: ready.channels,
            device_name: ready.device_name,
            hal_status: ready.hal_status,
        }),
        Ok(Err(error)) => {
            let _ = thread.join();
            unsafe {
                let _ = CloseHandle(wake_event.0);
            }
            Err(error)
        }
        Err(_) => {
            let _ = thread.join();
            unsafe {
                let _ = CloseHandle(wake_event.0);
            }
            Err(ExclusiveOpenError::Unavailable(
                "WASAPI exclusive worker terminated during startup".into(),
            ))
        }
    }
}

/// One candidate `WAVEFORMATEXTENSIBLE` (or plain `WAVEFORMATEX`) to probe with `IsFormatSupported`.
#[derive(Clone, Copy)]
struct FormatSpec {
    sample_rate: u32,
    channels: u16,
    pcm: ExclusivePcmFormat,
    wave: WAVEFORMATEXTENSIBLE,
}

impl FormatSpec {
    fn extensible(
        sample_rate: u32,
        channels: u16,
        pcm: ExclusivePcmFormat,
        channel_mask: u32,
    ) -> Self {
        let container_bits = pcm.container_bits();
        let block_align = channels * (container_bits / 8);
        let avg_bytes_per_sec = sample_rate * u32::from(block_align);
        let cb_size = (mem::size_of::<WAVEFORMATEXTENSIBLE>() - mem::size_of::<WAVEFORMATEX>())
            as u16;
        let wave = WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
                nChannels: channels,
                nSamplesPerSec: sample_rate,
                nAvgBytesPerSec: avg_bytes_per_sec,
                nBlockAlign: block_align,
                wBitsPerSample: container_bits,
                cbSize: cb_size,
            },
            Samples: WAVEFORMATEXTENSIBLE_0 {
                wValidBitsPerSample: pcm.valid_bits(),
            },
            dwChannelMask: channel_mask,
            SubFormat: KSDATAFORMAT_SUBTYPE_PCM,
        };
        Self {
            sample_rate,
            channels,
            pcm,
            wave,
        }
    }

    fn plain_pcm(sample_rate: u32, channels: u16, pcm: ExclusivePcmFormat) -> Self {
        let container_bits = pcm.container_bits();
        let block_align = channels * (container_bits / 8);
        let avg_bytes_per_sec = sample_rate * u32::from(block_align);
        let wave = WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: channels,
                nSamplesPerSec: sample_rate,
                nAvgBytesPerSec: avg_bytes_per_sec,
                nBlockAlign: block_align,
                wBitsPerSample: container_bits,
                cbSize: 0,
            },
            Samples: WAVEFORMATEXTENSIBLE_0 {
                wValidBitsPerSample: pcm.valid_bits(),
            },
            dwChannelMask: 0,
            SubFormat: KSDATAFORMAT_SUBTYPE_PCM,
        };
        Self {
            sample_rate,
            channels,
            pcm,
            wave,
        }
    }

    fn as_ptr(&self) -> *const WAVEFORMATEX {
        &self.wave.Format as *const WAVEFORMATEX
    }
}

struct MixInfo {
    sample_rate: u32,
    channels: u16,
    channel_mask: u32,
}

fn read_mix_info(client: &IAudioClient) -> Option<MixInfo> {
    let ptr = unsafe { client.GetMixFormat().ok()? };
    if ptr.is_null() {
        return None;
    }
    let info = unsafe {
        let fmt = *ptr;
        let channel_mask = if u32::from(fmt.wFormatTag) == WAVE_FORMAT_EXTENSIBLE {
            (*(ptr as *const WAVEFORMATEXTENSIBLE)).dwChannelMask
        } else if fmt.nChannels == 2 {
            SPEAKER_STEREO
        } else {
            KSAUDIO_SPEAKER_DIRECTOUT
        };
        MixInfo {
            sample_rate: fmt.nSamplesPerSec,
            channels: fmt.nChannels,
            channel_mask,
        }
    };
    unsafe { CoTaskMemFree(Some(ptr as *const _)) };
    Some(info)
}

/// Collects all candidate exclusive PCM formats accepted by `IsFormatSupported` in priority order.
///
/// Returning every supported candidate (instead of only the first) lets `open_best_exclusive`
/// fall through to the next layout if a buggy driver passes `IsFormatSupported` for e.g. 24-in-32
/// but rejects it in `Initialize`.
fn supported_formats(
    client: &IAudioClient,
    mix: &MixInfo,
    source_rate: Option<u32>,
    auto_sample_rate: bool,
    dop: bool,
) -> Vec<FormatSpec> {
    let rates = candidate_rates(source_rate, mix.sample_rate, auto_sample_rate, dop);
    let formats = ExclusivePcmFormat::candidates(dop);

    // Try stereo first (2 channels), then the endpoint's native multichannel layout if > 2ch.
    let mut channel_layouts: Vec<(u16, u32)> =
        vec![(2, SPEAKER_STEREO), (2, KSAUDIO_SPEAKER_DIRECTOUT)];
    if mix.channels > 2 {
        channel_layouts.push((mix.channels, mix.channel_mask));
        channel_layouts.push((mix.channels, KSAUDIO_SPEAKER_DIRECTOUT));
    } else if !dop && mix.channels == 1 {
        channel_layouts.push((1, 0x4)); // SPEAKER_FRONT_CENTER
    }

    let mut supported = Vec::new();
    for &rate in &rates {
        for &pcm in formats {
            for &(channels, mask) in &channel_layouts {
                let spec = FormatSpec::extensible(rate, channels, pcm, mask);
                let hr = unsafe {
                    client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, spec.as_ptr(), None)
                };
                if hr.0 == 0 {
                    supported.push(spec);
                }
            }
            // Some legacy drivers only accept plain WAVE_FORMAT_PCM for 16-bit or packed 24-bit.
            if matches!(pcm, ExclusivePcmFormat::I16 | ExclusivePcmFormat::I24Packed) {
                let spec = FormatSpec::plain_pcm(rate, 2, pcm);
                let hr = unsafe {
                    client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, spec.as_ptr(), None)
                };
                if hr.0 == 0 {
                    supported.push(spec);
                }
            }
        }
    }
    supported
}

/// Initializes an event-driven exclusive `IAudioClient`, automatically retrying once on
/// `AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED` per MSDN's alignment formula.
fn initialize_exclusive(
    device: &IMMDevice,
    client: IAudioClient,
    spec: &FormatSpec,
) -> Result<(IAudioClient, u32), InitFailure> {
    let mut default_period = 0i64;
    let mut min_period = 0i64;
    unsafe {
        client
            .GetDevicePeriod(Some(&mut default_period), Some(&mut min_period))
            .map_err(|e| InitFailure::Format(format!("GetDevicePeriod failed: {e}")))?;
    }
    // Use the driver's own default exclusive period (per MSDN); clamping upward can fail on USB
    // DACs whose maximum exclusive FIFO period at 192–384 kHz is shorter than 10 ms.
    let period = if default_period > 0 {
        default_period
    } else if min_period > 0 {
        min_period
    } else {
        100_000
    };

    let first = unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_EXCLUSIVE,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            period,
            period,
            spec.as_ptr(),
            None,
        )
    };

    let active_client = match first {
        Ok(()) => client,
        Err(error) if error.code() == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED => {
            // MSDN: query the hardware-aligned buffer size, compute its 100-ns duration, and
            // re-activate a fresh IAudioClient because the previous instance is now invalid.
            let aligned_frames = unsafe { client.GetBufferSize() }.map_err(|e| {
                InitFailure::Format(format!("GetBufferSize after misalignment: {e}"))
            })?;
            let aligned_period = ((10_000_000.0 * f64::from(aligned_frames))
                / f64::from(spec.sample_rate)
                + 0.5) as i64;
            drop(client);

            let retry_client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
                .map_err(|e| {
                    InitFailure::Format(format!("IMMDevice::Activate retry failed: {e}"))
                })?;
            unsafe {
                retry_client.Initialize(
                    AUDCLNT_SHAREMODE_EXCLUSIVE,
                    AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                    aligned_period,
                    aligned_period,
                    spec.as_ptr(),
                    None,
                )
            }
            .map_err(classify_init_error)?;
            retry_client
        }
        Err(error) => return Err(classify_init_error(error)),
    };

    let buffer_frames = unsafe { active_client.GetBufferSize() }
        .map_err(|e| InitFailure::Format(format!("GetBufferSize failed: {e}")))?;
    if buffer_frames == 0 {
        return Err(InitFailure::Format(
            "WASAPI returned zero buffer size".into(),
        ));
    }
    Ok((active_client, buffer_frames))
}

enum InitFailure {
    /// Device is held exclusively by another app (`AUDCLNT_E_DEVICE_IN_USE`) or exclusive mode is
    /// disabled in Windows sound settings (`AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED`). Stop probing.
    Terminal(ExclusiveOpenError),
    /// This specific format/layout failed `Initialize`; try the next supported candidate.
    Format(String),
}

fn classify_init_error(error: windows::core::Error) -> InitFailure {
    let code = error.code();
    if code == AUDCLNT_E_DEVICE_IN_USE {
        InitFailure::Terminal(ExclusiveOpenError::Busy)
    } else if code == AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED {
        InitFailure::Terminal(ExclusiveOpenError::Unavailable(
            "Exclusive mode is disabled for this device in Windows sound settings".into(),
        ))
    } else {
        InitFailure::Format(format!("IAudioClient::Initialize failed: {error}"))
    }
}

/// Tries each `IsFormatSupported` candidate until `IAudioClient::Initialize` succeeds.
fn open_best_exclusive(
    device: &IMMDevice,
    initial_client: IAudioClient,
    candidates: &[FormatSpec],
) -> Result<(IAudioClient, u32, FormatSpec), ExclusiveOpenError> {
    let mut client = Some(initial_client);
    let mut last_error = "No supported WASAPI Exclusive PCM format for this track".to_string();

    for &spec in candidates {
        let active = match client.take() {
            Some(c) => c,
            None => unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(|e| {
                ExclusiveOpenError::Unavailable(format!("IMMDevice::Activate failed: {e}"))
            })?,
        };
        match initialize_exclusive(device, active, &spec) {
            Ok((initialized, buffer_frames)) => return Ok((initialized, buffer_frames, spec)),
            Err(InitFailure::Terminal(error)) => return Err(error),
            Err(InitFailure::Format(reason)) => last_error = reason,
        }
    }
    Err(ExclusiveOpenError::Unavailable(last_error))
}

#[allow(clippy::too_many_arguments)]
fn worker_main(
    shared: Arc<Shared>,
    preferred: Option<&str>,
    source_rate: Option<u32>,
    auto_sample_rate: bool,
    dop: bool,
    wake_event: EventHandle,
    commands: Receiver<StreamCmd>,
    ready_tx: Sender<Result<WorkerReady, ExclusiveOpenError>>,
) {
    // Declared first so every COM object created below is dropped BEFORE `CoUninitialize`.
    let _com = win_hal::ComGuard::new();
    let active = match setup_worker(&shared, preferred, source_rate, auto_sample_rate, dop) {
        Ok((ready, active)) => {
            if ready_tx.send(Ok(ready)).is_err() {
                drop(active);
                return;
            }
            active
        }
        Err(error) => {
            let _ = ready_tx.send(Err(error));
            return;
        }
    };

    // Boost this thread into Windows MMCSS "Pro Audio" scheduling class while streaming.
    let mut mmcss_task = 0u32;
    let mmcss_handle = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut mmcss_task).ok() };

    run_loop(active, wake_event, commands);

    if let Some(handle) = mmcss_handle {
        unsafe {
            let _ = AvRevertMmThreadCharacteristics(handle);
        }
    }
}

struct ActiveWorker {
    audio_client: IAudioClient,
    render_client: IAudioRenderClient,
    buffer_event: HANDLE,
    buffer_frames: u32,
    channels: usize,
    pcm: ExclusivePcmFormat,
    latency_seconds: f64,
    state: CallbackState,
    dither: TpdfDither,
}

impl Drop for ActiveWorker {
    fn drop(&mut self) {
        unsafe {
            let _ = self.audio_client.Stop();
            let _ = CloseHandle(self.buffer_event);
        }
    }
}

fn setup_worker(
    shared: &Arc<Shared>,
    preferred: Option<&str>,
    source_rate: Option<u32>,
    auto_sample_rate: bool,
    dop: bool,
) -> Result<(WorkerReady, ActiveWorker), ExclusiveOpenError> {
    let device = win_hal::find_endpoint(preferred)
        .ok_or_else(|| ExclusiveOpenError::Unavailable("No audio output device".into()))?;
    let transport = win_hal::endpoint_transport(&device);
    if !transport.supports_direct_hal() {
        return Err(ExclusiveOpenError::NotDirectHardware);
    }
    let device_name =
        win_hal::endpoint_name(&device).unwrap_or_else(|| "Audio output".to_string());

    let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
        .map_err(|e| ExclusiveOpenError::Unavailable(format!("IMMDevice::Activate failed: {e}")))?;
    let mix = read_mix_info(&client)
        .ok_or_else(|| ExclusiveOpenError::Unavailable("GetMixFormat failed".into()))?;

    let candidates = supported_formats(&client, &mix, source_rate, auto_sample_rate, dop);
    if candidates.is_empty() {
        return Err(ExclusiveOpenError::Unavailable(
            "No supported WASAPI Exclusive PCM format for this track".into(),
        ));
    }
    let (audio_client, buffer_frames, spec) = open_best_exclusive(&device, client, &candidates)?;

    let buffer_event = unsafe { CreateEventW(None, false, false, None) }
        .map_err(|e| ExclusiveOpenError::Unavailable(format!("CreateEventW failed: {e}")))?;
    if let Err(error) = unsafe { audio_client.SetEventHandle(buffer_event) } {
        unsafe {
            let _ = CloseHandle(buffer_event);
        }
        return Err(ExclusiveOpenError::Unavailable(format!(
            "SetEventHandle failed: {error}"
        )));
    }

    let render_client: IAudioRenderClient = match unsafe { audio_client.GetService() } {
        Ok(rc) => rc,
        Err(error) => {
            unsafe {
                let _ = CloseHandle(buffer_event);
            }
            return Err(ExclusiveOpenError::Unavailable(format!(
                "GetService(IAudioRenderClient) failed: {error}"
            )));
        }
    };

    // MSDN: prefill the initial exclusive buffer with silence before Start() so the first event
    // callback fires cleanly.
    let prefill = unsafe {
        render_client
            .GetBuffer(buffer_frames)
            .and_then(|_| render_client.ReleaseBuffer(buffer_frames, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32))
    };
    if let Err(error) = prefill {
        unsafe {
            let _ = CloseHandle(buffer_event);
        }
        return Err(ExclusiveOpenError::Unavailable(format!(
            "Initial exclusive buffer prefill failed: {error}"
        )));
    }

    let stream_latency = unsafe { audio_client.GetStreamLatency().unwrap_or(0) } as f64 / 10_000_000.0;
    let buffer_secs = f64::from(buffer_frames) / f64::from(spec.sample_rate);
    let latency_seconds = stream_latency.max(buffer_secs).clamp(0.0, 1.0);

    let sample_rate = spec.sample_rate;
    let channels = usize::from(spec.channels);
    let capacity = ((f64::from(sample_rate) * RING_SECONDS).ceil() as usize) * CHANNELS;
    let (samples, samples_consumer) = rtrb::RingBuffer::<f32>::new(capacity);
    let (markers, markers_consumer) = rtrb::RingBuffer::<Marker>::new(MARKER_CAPACITY);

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
        sample_rate: f64::from(sample_rate),
        scratch: vec![0.0; (buffer_frames as usize).max(16_384) * CHANNELS],
        dsp: DspChain::new(f64::from(sample_rate), {
            shared.dsp_pending.lock().take();
            shared.dsp.lock().clone()
        }),
        transport: 0.0,
        transport_step: 1.0 / (TRANSPORT_FADE_SECONDS * f64::from(sample_rate)),
        dop: dop.then(DopStamp::default),
    };

    let hal_status = HalStatus {
        device_id: 0,
        exclusive_active: true,
        exclusive_blocked: false,
        integer_mode: true,
        bit_depth: Some(spec.pcm.valid_bits() as u8),
        float_output: false,
        os_processing: false,
        hardware_rate: Some(sample_rate),
        transport,
    };

    let ready = WorkerReady {
        samples,
        markers,
        sample_rate,
        channels,
        device_name,
        hal_status,
    };
    let active = ActiveWorker {
        audio_client,
        render_client,
        buffer_event,
        buffer_frames,
        channels,
        pcm: spec.pcm,
        latency_seconds,
        state,
        dither: TpdfDither::default(),
    };
    Ok((ready, active))
}

fn run_loop(mut worker: ActiveWorker, wake_event: EventHandle, commands: Receiver<StreamCmd>) {
    let mut running = false;
    let handles = [wake_event.0, worker.buffer_event];
    let frame_bytes = worker.channels * worker.pcm.bytes_per_sample();

    loop {
        // Drain any queued commands before waiting.
        let mut terminate = false;
        while let Ok(cmd) = commands.try_recv() {
            match cmd {
                StreamCmd::Play => {
                    if !running {
                        if unsafe { worker.audio_client.Start() }.is_err() {
                            worker.state.shared.stream_failed.store(true, Ordering::Release);
                            return;
                        }
                        running = true;
                    }
                }
                StreamCmd::Pause => {
                    if running {
                        let _ = unsafe { worker.audio_client.Stop() };
                        running = false;
                    }
                }
                StreamCmd::Terminate => {
                    terminate = true;
                    break;
                }
            }
        }
        if terminate {
            break;
        }

        let wait_count = if running { &handles[..] } else { &handles[..1] };
        let signaled = unsafe { WaitForMultipleObjects(wait_count, false, WAIT_TIMEOUT_MS) };
        // A timeout while started means the DAC went away: the engine reopens the output (and
        // pauses first if the device was unplugged) once it sees `stream_failed`.
        if signaled == WAIT_FAILED || (running && signaled == WAIT_TIMEOUT) {
            worker.state.shared.stream_failed.store(true, Ordering::Release);
            return;
        }

        // `WAIT_OBJECT_0 + 1` is `buffer_event`.
        if running && signaled.0 == WAIT_OBJECT_0.0 + 1 {
            let frames = worker.buffer_frames as usize;
            let ptr = match unsafe { worker.render_client.GetBuffer(worker.buffer_frames) } {
                Ok(ptr) => ptr,
                Err(error) if error.code() == AUDCLNT_E_BUFFER_TOO_LARGE => continue,
                Err(_) => {
                    worker.state.shared.stream_failed.store(true, Ordering::Release);
                    return;
                }
            };

            worker.state.render(frames, worker.latency_seconds);
            let exact = worker.state.dsp.was_exact() && worker.state.transport == 1.0;
            let byte_len = frames * frame_bytes;
            let out = unsafe { slice::from_raw_parts_mut(ptr, byte_len) };
            let stereo = &worker.state.scratch[..frames * CHANNELS];
            let dither = (!exact && worker.pcm == ExclusivePcmFormat::I16)
                .then_some(&mut worker.dither);
            write_pcm_bytes(worker.pcm, out, stereo, worker.channels, dither);

            if unsafe { worker.render_client.ReleaseBuffer(worker.buffer_frames, 0) }.is_err() {
                worker.state.shared.stream_failed.store(true, Ordering::Release);
                return;
            }
        }
    }
}
