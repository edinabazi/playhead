//! One decoding pass that produces everything the renderer used to compute from a fully decoded
//! `AudioBuffer`: waveform peaks, tempo, musical key and integrated loudness. The renderer decoded
//! at 16 kHz, so analysis runs on a 16 kHz stream too and gives the same numbers.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use serde::Serialize;

use crate::decode::AudioFile;
use crate::dsp::{BiquadCoefficients, BiquadState};
use crate::error::{CoreError, Result};
use crate::resample::StreamResampler;

pub const ANALYSIS_SAMPLE_RATE: u32 = 16_000;
pub const WAVEFORM_PEAK_RATE: f64 = 20.0;
pub const WAVEFORM_MAX_PEAKS: usize = 24_000;
/// Peaks are first gathered at this resolution, then merged into the requested bucket count.
const FINE_BIN_FRAMES: usize = 50;
const KEY_MAX_SECONDS: f64 = 120.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct AnalysisOptions {
    pub peaks: bool,
    pub bpm: bool,
    pub key: bool,
    pub loudness: bool,
    /// Duration from the library, used when the container does not state one.
    pub fallback_duration: f64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicalKey {
    pub tonic: u32,
    pub mode: &'static str,
    pub camelot: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisResult {
    /// Decoded length in seconds.
    pub duration: f64,
    pub sample_rate: u32,
    pub channels: u32,
    pub peaks: Option<Vec<f32>>,
    /// Detected tempo before rounding, like web-audio-beat-detector's result.
    pub tempo: Option<f64>,
    pub bpm: Option<u32>,
    pub key: Option<MusicalKey>,
    pub loudness_db: Option<f64>,
}

pub fn expected_peak_count(duration: f64) -> usize {
    let duration = if duration.is_finite() && duration > 0.0 { duration } else { 0.0 };
    ((duration * WAVEFORM_PEAK_RATE).ceil() as usize).clamp(1, WAVEFORM_MAX_PEAKS)
}

pub fn analyze_file(path: &Path, options: AnalysisOptions, cancel: &AtomicBool) -> Result<AnalysisResult> {
    analyze_audio(AudioFile::open(path)?, options, cancel)
}

pub fn analyze_bytes(
    bytes: Vec<u8>,
    extension: Option<&str>,
    options: AnalysisOptions,
    cancel: &AtomicBool,
) -> Result<AnalysisResult> {
    analyze_audio(AudioFile::open_bytes(bytes, extension)?, options, cancel)
}

fn analyze_audio(mut file: AudioFile, options: AnalysisOptions, cancel: &AtomicBool) -> Result<AnalysisResult> {
    let channels = file.channels.max(1);
    let source_rate = file.sample_rate;

    // Fast path: waveform peaks only need max-magnitude mono buckets, so skip resampling entirely.
    if options.peaks && !options.bpm && !options.key && !options.loudness {
        let fine_bin = ((source_rate as f64 / 320.0).round() as usize).max(1);
        let mut peaks = PeakAnalyzer::with_bin_frames(fine_bin);
        let mut decoded = Vec::new();
        let mut frames = 0usize;
        while file.next_chunk(&mut decoded)?.is_some() {
            if cancel.load(Ordering::Relaxed) {
                return Err(CoreError::Cancelled);
            }
            let chunk_frames = decoded.len() / channels;
            peaks.push_interleaved(&decoded, channels);
            frames += chunk_frames;
        }
        if frames == 0 {
            return Err(CoreError::Decode("The file contains no audio".into()));
        }
        let duration = frames as f64 / source_rate as f64;
        let waveform_duration = if duration > 0.0 { duration } else { options.fallback_duration };
        return Ok(AnalysisResult {
            duration,
            sample_rate: source_rate,
            channels: channels as u32,
            peaks: Some(peaks.finish(frames, waveform_duration, source_rate)),
            ..Default::default()
        });
    }

    let expected_frames = file
        .num_frames
        .map(|frames| frames as f64 / source_rate as f64)
        .or(file.duration)
        .or((options.fallback_duration > 0.0).then_some(options.fallback_duration))
        .map(|seconds| (seconds * ANALYSIS_SAMPLE_RATE as f64).round() as usize);

    // Only loudness needs per-channel K-weighting; downmixing to mono before resampling halves
    // resampling CPU work for stereo tracks when analyzing waveform, BPM, or key.
    let downmix_before_resample = !options.loudness && channels > 1;
    let resample_channels = if downmix_before_resample { 1 } else { channels };
    let mut resampler =
        StreamResampler::new_fast(source_rate, ANALYSIS_SAMPLE_RATE, resample_channels)?;
    let mut analyzers = Analyzers::new(options, resample_channels, expected_frames);
    let mut decoded = Vec::new();
    let mut mono_buf = Vec::new();
    let mut resampled = Vec::new();
    while file.next_chunk(&mut decoded)?.is_some() {
        if cancel.load(Ordering::Relaxed) {
            return Err(CoreError::Cancelled);
        }
        resampled.clear();
        if downmix_before_resample {
            downmix_to_mono(&decoded, channels, &mut mono_buf);
            resampler.process(&mono_buf, &mut resampled)?;
        } else {
            resampler.process(&decoded, &mut resampled)?;
        }
        analyzers.push(&resampled);
    }
    resampled.clear();
    resampler.flush(&mut resampled)?;
    analyzers.push(&resampled);

    let frames = analyzers.frames;
    if frames == 0 {
        return Err(CoreError::Decode("The file contains no audio".into()));
    }
    let duration = frames as f64 / ANALYSIS_SAMPLE_RATE as f64;
    let mut result = AnalysisResult {
        duration,
        sample_rate: source_rate,
        channels: channels as u32,
        ..Default::default()
    };
    if let Some(peaks) = analyzers.peaks.take() {
        let waveform_duration = if duration > 0.0 { duration } else { options.fallback_duration };
        result.peaks = Some(peaks.finish(frames, waveform_duration, ANALYSIS_SAMPLE_RATE));
    }
    if let Some(bpm) = analyzers.bpm.take() {
        if let Some(tempo) = bpm.finish() {
            let rounded = tempo.round();
            if rounded.is_finite() && rounded > 0.0 {
                result.tempo = Some(tempo);
                result.bpm = Some(rounded as u32);
            }
        }
    }
    if let Some(key) = analyzers.key.take() {
        result.key = key.finish(frames);
    }
    if let Some(loudness) = analyzers.loudness.take() {
        result.loudness_db = loudness.finish(frames);
    }
    Ok(result)
}

#[inline]
fn downmix_to_mono(interleaved: &[f32], channels: usize, out: &mut Vec<f32>) {
    out.clear();
    let frames = interleaved.len() / channels;
    out.reserve(frames);
    if channels == 2 {
        for pair in interleaved.as_chunks::<2>().0 {
            out.push((pair[0] + pair[1]) * 0.5);
        }
    } else {
        let inv = 1.0 / channels as f32;
        for frame in interleaved.chunks_exact(channels) {
            out.push(frame.iter().sum::<f32>() * inv);
        }
    }
}

struct Analyzers {
    channels: usize,
    frames: usize,
    peaks: Option<PeakAnalyzer>,
    bpm: Option<TempoAnalyzer>,
    key: Option<KeyAnalyzer>,
    loudness: Option<LoudnessAnalyzer>,
}

impl Analyzers {
    fn new(options: AnalysisOptions, channels: usize, expected_frames: Option<usize>) -> Self {
        Self {
            channels,
            frames: 0,
            peaks: options.peaks.then(PeakAnalyzer::default),
            bpm: options.bpm.then(|| TempoAnalyzer::new(expected_frames)),
            key: options.key.then(|| KeyAnalyzer::new(expected_frames)),
            loudness: options.loudness.then(|| LoudnessAnalyzer::new(channels)),
        }
    }

    fn push(&mut self, interleaved: &[f32]) {
        let channels = self.channels;
        let frames = interleaved.len() / channels;
        if channels == 1 {
            for (frame, &mono) in interleaved.iter().enumerate() {
                let index = self.frames + frame;
                if let Some(peaks) = self.peaks.as_mut() {
                    peaks.push(mono);
                }
                if let Some(bpm) = self.bpm.as_mut() {
                    bpm.push(mono);
                }
                if let Some(key) = self.key.as_mut() {
                    key.push(index, mono);
                }
                if let Some(loudness) = self.loudness.as_mut() {
                    loudness.push(index, std::slice::from_ref(&mono));
                }
            }
            self.frames += frames;
            return;
        }
        let inv_channels = 1.0 / channels as f32;
        for (frame, samples) in interleaved.chunks_exact(channels).enumerate() {
            let index = self.frames + frame;
            let mono = if channels == 2 {
                (samples[0] + samples[1]) * 0.5
            } else {
                samples.iter().sum::<f32>() * inv_channels
            };
            if let Some(peaks) = self.peaks.as_mut() {
                peaks.push(mono);
            }
            if let Some(bpm) = self.bpm.as_mut() {
                bpm.push(samples[0]);
            }
            if let Some(key) = self.key.as_mut() {
                key.push(index, mono);
            }
            if let Some(loudness) = self.loudness.as_mut() {
                loudness.push(index, samples);
            }
        }
        self.frames += frames;
    }
}

/// Waveform: for each bucket, the mono sample with the largest magnitude (keeping its sign),
/// normalised so the loudest bucket is ±1. Matches `buildWaveformCachePeaks`.
struct PeakAnalyzer {
    fine: Vec<f32>,
    fine_bin_frames: usize,
    current: f32,
    in_bin: usize,
}

impl Default for PeakAnalyzer {
    fn default() -> Self {
        Self::with_bin_frames(FINE_BIN_FRAMES)
    }
}

impl PeakAnalyzer {
    fn with_bin_frames(fine_bin_frames: usize) -> Self {
        Self {
            fine: Vec::new(),
            fine_bin_frames: fine_bin_frames.max(1),
            current: 0.0,
            in_bin: 0,
        }
    }

    #[inline]
    fn push(&mut self, sample: f32) {
        if sample.abs() > self.current.abs() {
            self.current = sample;
        }
        self.in_bin += 1;
        if self.in_bin == self.fine_bin_frames {
            self.fine.push(self.current);
            self.current = 0.0;
            self.in_bin = 0;
        }
    }

    fn push_interleaved(&mut self, interleaved: &[f32], channels: usize) {
        if channels == 1 {
            for &sample in interleaved {
                self.push(sample);
            }
        } else if channels == 2 {
            for pair in interleaved.as_chunks::<2>().0 {
                self.push((pair[0] + pair[1]) * 0.5);
            }
        } else {
            let inv = 1.0 / channels as f32;
            for frame in interleaved.chunks_exact(channels) {
                self.push(frame.iter().sum::<f32>() * inv);
            }
        }
    }

    fn finish(mut self, frames: usize, duration: f64, sample_rate: u32) -> Vec<f32> {
        if self.in_bin > 0 {
            self.fine.push(self.current);
        }
        let peak_count = expected_peak_count(duration);
        let sample_length = if duration.is_finite() && duration > 0.0 {
            frames.min(((duration * sample_rate as f64).round() as usize).max(1))
        } else {
            frames
        };
        let mut peaks = Vec::with_capacity(peak_count);
        let mut largest = 0.0f32;
        let bin_frames = self.fine_bin_frames;
        for index in 0..peak_count {
            let start = index * sample_length / peak_count;
            let end = ((index + 1) * sample_length / peak_count).max(start + 1).min(sample_length);
            let first_bin = start / bin_frames;
            let last_bin = end.saturating_sub(1) / bin_frames;
            let mut strongest = 0.0f32;
            let last = last_bin.min(self.fine.len().saturating_sub(1));
            if first_bin <= last {
                for &value in &self.fine[first_bin..=last] {
                    if value.abs() > strongest.abs() {
                        strongest = value;
                    }
                }
            }
            largest = largest.max(strongest.abs());
            peaks.push(strongest);
        }
        if largest > 0.0 {
            let inv = 1.0 / largest;
            for peak in peaks.iter_mut() {
                *peak *= inv;
            }
        }
        peaks
    }
}

/// Port of web-audio-beat-detector: a 240 Hz low-pass of the first channel, peak picking at
/// falling thresholds, then interval histograms grouped into tempo buckets (90–180 BPM).
struct TempoAnalyzer {
    filter: BiquadCoefficients,
    state: BiquadState,
    samples: Vec<i16>,
    maximum: f32,
}

const TEMPO_SCALE: f32 = 32_767.0;

impl TempoAnalyzer {
    fn new(expected_frames: Option<usize>) -> Self {
        Self {
            filter: BiquadCoefficients::lowpass(240.0, 1.0, ANALYSIS_SAMPLE_RATE as f64),
            state: BiquadState::default(),
            samples: Vec::with_capacity(expected_frames.unwrap_or(0).min(200_000_000)),
            maximum: 0.0,
        }
    }

    #[inline]
    fn push(&mut self, sample: f32) {
        let filtered = self.state.process(&self.filter, sample as f64) as f32;
        if filtered > self.maximum {
            self.maximum = filtered;
        }
        // Quantised storage keeps long DJ mixes affordable; thresholds are relative to the maximum.
        self.samples.push((filtered.clamp(-1.0, 1.0) * TEMPO_SCALE).round() as i16);
    }

    fn finish(self) -> Option<f64> {
        let sample_rate = ANALYSIS_SAMPLE_RATE as f64;
        let maximum = self.maximum.min(1.0) as f64;
        let minimum_threshold = maximum * 0.3;
        let mut peaks: Vec<usize> = Vec::new();
        let mut threshold = maximum - maximum * 0.05;
        if maximum > 0.25 {
            while peaks.len() < 30 && threshold >= minimum_threshold {
                peaks = peaks_at_threshold(&self.samples, threshold, sample_rate);
                threshold -= maximum * 0.05;
            }
        }
        let intervals = count_intervals_between_nearby_peaks(&peaks);
        let mut buckets = group_neighbors_by_tempo(&intervals, sample_rate, 90.0, 180.0);
        // Stable sort, like Array.prototype.sort.
        buckets.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        buckets.first().map(|bucket| bucket.tempo)
    }
}

fn peaks_at_threshold(samples: &[i16], threshold: f64, sample_rate: f64) -> Vec<usize> {
    let mut peaks = Vec::new();
    let scaled = threshold * TEMPO_SCALE as f64;
    if scaled >= f64::from(i16::MAX) {
        return peaks;
    }
    let threshold_i16 = scaled.floor().max(f64::from(i16::MIN)) as i16;
    let mut last_above = false;
    let skip = (sample_rate / 4.0 - 1.0) as usize;
    let mut index = 0usize;
    let length = samples.len();
    while index < length {
        if samples[index] > threshold_i16 {
            last_above = true;
        } else if last_above {
            last_above = false;
            peaks.push(index - 1);
            index += skip;
        }
        index += 1;
    }
    if last_above {
        peaks.push(length - 1);
    }
    peaks
}

struct IntervalBucket {
    interval: usize,
    count: usize,
}

fn count_intervals_between_nearby_peaks(peaks: &[usize]) -> Vec<IntervalBucket> {
    let mut buckets: Vec<IntervalBucket> = Vec::new();
    let mut lookup: HashMap<usize, usize> = HashMap::new();
    for (index, peak) in peaks.iter().enumerate() {
        let length = (peaks.len() - index).min(10);
        for offset in 1..length {
            let interval = peaks[index + offset] - peak;
            match lookup.get(&interval) {
                Some(&position) => buckets[position].count += 1,
                None => {
                    lookup.insert(interval, buckets.len());
                    buckets.push(IntervalBucket { interval, count: 1 });
                }
            }
        }
    }
    buckets
}

struct TempoBucket {
    tempo: f64,
    score: f64,
    peaks: usize,
    order: usize,
}

fn group_neighbors_by_tempo(
    intervals: &[IntervalBucket],
    sample_rate: f64,
    min_tempo: f64,
    max_tempo: f64,
) -> Vec<TempoBucket> {
    let mut by_tempo: HashMap<u64, usize> = HashMap::with_capacity(intervals.len());
    let mut tempo_buckets: Vec<TempoBucket> = Vec::with_capacity(intervals.len());
    for bucket in intervals {
        if bucket.interval == 0 {
            continue;
        }
        let mut theoretical = 60.0 / (bucket.interval as f64 / sample_rate);
        while theoretical < min_tempo {
            theoretical *= 2.0;
        }
        while theoretical > max_tempo {
            theoretical /= 2.0;
        }
        if theoretical < min_tempo {
            continue;
        }
        match by_tempo.get(&theoretical.to_bits()) {
            Some(&idx) => {
                tempo_buckets[idx].peaks += bucket.count;
            }
            None => {
                let order = tempo_buckets.len();
                by_tempo.insert(theoretical.to_bits(), order);
                tempo_buckets.push(TempoBucket {
                    tempo: theoretical,
                    score: 0.0,
                    peaks: bucket.count,
                    order,
                });
            }
        }
    }
    // Sort by tempo so ±0.5 BPM neighbors form a contiguous window: O(M log M) instead of O(M²).
    tempo_buckets.sort_by(|a, b| a.tempo.total_cmp(&b.tempo));
    for bucket in tempo_buckets.iter_mut() {
        bucket.score = bucket.peaks as f64;
    }
    let len = tempo_buckets.len();
    for i in 0..len {
        let tempo_i = tempo_buckets[i].tempo;
        let peaks_i = tempo_buckets[i].peaks as f64;
        let mut j = i + 1;
        while j < len {
            let diff_bpm = tempo_buckets[j].tempo - tempo_i;
            if diff_bpm >= 0.5 {
                break;
            }
            let weight = 1.0 - diff_bpm * 2.0;
            let peaks_j = tempo_buckets[j].peaks as f64;
            tempo_buckets[i].score += weight * peaks_j;
            tempo_buckets[j].score += weight * peaks_i;
            j += 1;
        }
    }
    // Restore original insertion order so stable sort ties match the original algorithm.
    tempo_buckets.sort_by_key(|b| b.order);
    tempo_buckets
}

/// Chromagram over (up to) the middle two minutes, correlated with Krumhansl–Kessler profiles.
/// Port of `detectKeyFromBuffer`.
struct KeyAnalyzer {
    expected_frames: Option<usize>,
    window: Option<(usize, usize)>,
    /// Used when `expected_frames` is unknown so we can pick the middle window at finish.
    mono: Vec<f32>,
    /// Streaming 2-frame buffer when `window` is known (avoids holding 7.6 MB in RAM).
    pair_buf: Vec<f32>,
    chroma: [f64; 12],
    keep_all: bool,
}

const KEY_FRAME_SIZE: usize = 4096;
const PITCH_NAMES: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
const MAJOR_PROFILE: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const MINOR_PROFILE: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.6, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
const CAMELOT_MAJOR: [u32; 12] = [8, 3, 10, 5, 12, 7, 2, 9, 4, 11, 6, 1];
const CAMELOT_MINOR: [u32; 12] = [5, 12, 7, 2, 9, 4, 11, 6, 1, 8, 3, 10];

struct KeyFftPlan {
    hann: [f64; KEY_FRAME_SIZE],
    bit_rev: [u16; KEY_FRAME_SIZE],
    /// Precomputed twiddle (cos, sin) per butterfly stage.
    twiddles: Vec<(f64, f64)>,
    bin_pitch_16k: [i8; KEY_FRAME_SIZE / 2],
}

fn key_fft_plan() -> &'static KeyFftPlan {
    static PLAN: OnceLock<KeyFftPlan> = OnceLock::new();
    PLAN.get_or_init(|| {
        let mut hann = [0.0f64; KEY_FRAME_SIZE];
        for (i, w) in hann.iter_mut().enumerate() {
            *w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / KEY_FRAME_SIZE as f64).cos();
        }
        let mut bit_rev = [0u16; KEY_FRAME_SIZE];
        let mut j = 0usize;
        for slot in bit_rev.iter_mut() {
            *slot = j as u16;
            let mut bit = KEY_FRAME_SIZE >> 1;
            while j & bit != 0 {
                j ^= bit;
                bit >>= 1;
            }
            j ^= bit;
        }
        // Total twiddle entries across stages 2, 4, ..., N: 1 + 2 + ... + N/2 = N - 1.
        let mut twiddles = Vec::with_capacity(KEY_FRAME_SIZE - 1);
        let mut size = 2;
        while size <= KEY_FRAME_SIZE {
            let half = size / 2;
            let step = -2.0 * std::f64::consts::PI / size as f64;
            for k in 0..half {
                let (sin, cos) = (step * k as f64).sin_cos();
                twiddles.push((cos, sin));
            }
            size <<= 1;
        }
        let bin_pitch_16k = compute_bin_pitch(ANALYSIS_SAMPLE_RATE as f64);
        KeyFftPlan {
            hann,
            bit_rev,
            twiddles,
            bin_pitch_16k,
        }
    })
}

fn compute_bin_pitch(sample_rate: f64) -> [i8; KEY_FRAME_SIZE / 2] {
    let mut bin_pitch = [-1i8; KEY_FRAME_SIZE / 2];
    for (bin, pitch) in bin_pitch.iter_mut().enumerate().skip(1) {
        let frequency = bin as f64 * sample_rate / KEY_FRAME_SIZE as f64;
        if !(55.0..=1760.0).contains(&frequency) {
            continue;
        }
        let midi = (12.0 * (frequency / 440.0).log2() + 69.0).round() as i64;
        *pitch = (((midi % 12) + 12) % 12) as i8;
    }
    bin_pitch
}

impl KeyAnalyzer {
    fn new(expected_frames: Option<usize>) -> Self {
        let analysis_length = (KEY_MAX_SECONDS * ANALYSIS_SAMPLE_RATE as f64) as usize;
        let window = expected_frames.map(|length| {
            let length_used = length.min(analysis_length);
            let offset = (length - length_used) / 2;
            (offset, offset + length_used)
        });
        let keep_all = expected_frames.is_none();
        Self {
            expected_frames,
            window,
            mono: Vec::new(),
            pair_buf: if keep_all {
                Vec::new()
            } else {
                Vec::with_capacity(KEY_FRAME_SIZE * 2)
            },
            chroma: [0.0; 12],
            keep_all,
        }
    }

    #[inline]
    fn push(&mut self, index: usize, sample: f32) {
        if self.keep_all {
            self.mono.push(sample);
            return;
        }
        if let Some((start, end)) = self.window {
            if index >= start && index < end {
                self.pair_buf.push(sample);
                if self.pair_buf.len() == KEY_FRAME_SIZE * 2 {
                    let plan = key_fft_plan();
                    let mut real = [0.0f64; KEY_FRAME_SIZE];
                    let mut imag = [0.0f64; KEY_FRAME_SIZE];
                    accumulate_two_frames(
                        &self.pair_buf[..KEY_FRAME_SIZE],
                        &self.pair_buf[KEY_FRAME_SIZE..],
                        plan,
                        &plan.bin_pitch_16k,
                        &mut real,
                        &mut imag,
                        &mut self.chroma,
                    );
                    self.pair_buf.clear();
                }
            }
        }
    }

    fn finish(mut self, frames: usize) -> Option<MusicalKey> {
        if self.keep_all || self.expected_frames.is_none() {
            let analysis_length =
                frames.min((KEY_MAX_SECONDS * ANALYSIS_SAMPLE_RATE as f64) as usize);
            let offset = (frames - analysis_length) / 2;
            let samples =
                &self.mono[offset.min(self.mono.len())..(offset + analysis_length).min(self.mono.len())];
            return key_from_chroma(&chromagram(samples, ANALYSIS_SAMPLE_RATE as f64));
        }
        if self.pair_buf.len() >= KEY_FRAME_SIZE {
            let plan = key_fft_plan();
            let mut real = [0.0f64; KEY_FRAME_SIZE];
            let mut imag = [0.0f64; KEY_FRAME_SIZE];
            accumulate_one_frame(
                &self.pair_buf[..KEY_FRAME_SIZE],
                plan,
                &plan.bin_pitch_16k,
                &mut real,
                &mut imag,
                &mut self.chroma,
            );
        }
        key_from_chroma(&self.chroma)
    }
}

pub fn describe_key(tonic: usize, minor: bool) -> MusicalKey {
    let camelot = if minor {
        format!("{}A", CAMELOT_MINOR[tonic])
    } else {
        format!("{}B", CAMELOT_MAJOR[tonic])
    };
    MusicalKey {
        tonic: tonic as u32,
        mode: if minor { "minor" } else { "major" },
        camelot,
        name: format!("{}{}", PITCH_NAMES[tonic], if minor { "m" } else { "" }),
    }
}

fn fft_with_plan(real: &mut [f64; KEY_FRAME_SIZE], imag: &mut [f64; KEY_FRAME_SIZE], plan: &KeyFftPlan) {
    let n = KEY_FRAME_SIZE;
    for (i, &rev) in plan.bit_rev.iter().enumerate() {
        let j = rev as usize;
        if i < j {
            real.swap(i, j);
            imag.swap(i, j);
        }
    }
    let mut size = 2;
    let mut tw_offset = 0usize;
    while size <= n {
        let half = size / 2;
        let stage_tw = &plan.twiddles[tw_offset..tw_offset + half];
        let mut start = 0;
        while start < n {
            for (k, &(w_real, w_imag)) in stage_tw.iter().enumerate() {
                let even = start + k;
                let odd = even + half;
                let r_odd = real[odd];
                let i_odd = imag[odd];
                let t_real = r_odd * w_real - i_odd * w_imag;
                let t_imag = r_odd * w_imag + i_odd * w_real;
                real[odd] = real[even] - t_real;
                imag[odd] = imag[even] - t_imag;
                real[even] += t_real;
                imag[even] += t_imag;
            }
            start += size;
        }
        tw_offset += half;
        size <<= 1;
    }
}

/// Packs two real frames into one complex FFT (`z = a + i*b`) and unpacks both spectra exactly.
fn accumulate_two_frames(
    frame_a: &[f32],
    frame_b: &[f32],
    plan: &KeyFftPlan,
    bin_pitch: &[i8; KEY_FRAME_SIZE / 2],
    real: &mut [f64; KEY_FRAME_SIZE],
    imag: &mut [f64; KEY_FRAME_SIZE],
    chroma: &mut [f64; 12],
) {
    for i in 0..KEY_FRAME_SIZE {
        let w = plan.hann[i];
        real[i] = frame_a[i] as f64 * w;
        imag[i] = frame_b[i] as f64 * w;
    }
    fft_with_plan(real, imag, plan);
    for bin in 1..KEY_FRAME_SIZE / 2 {
        let pitch = bin_pitch[bin];
        if pitch >= 0 {
            let mirror = KEY_FRAME_SIZE - bin;
            let zr_k = real[bin];
            let zi_k = imag[bin];
            let zr_m = real[mirror];
            let zi_m = imag[mirror];
            let ar = 0.5 * (zr_k + zr_m);
            let ai = 0.5 * (zi_k - zi_m);
            let br = 0.5 * (zi_k + zi_m);
            let bi = 0.5 * (zr_m - zr_k);
            chroma[pitch as usize] += (ar * ar + ai * ai).sqrt() + (br * br + bi * bi).sqrt();
        }
    }
}

fn accumulate_one_frame(
    frame: &[f32],
    plan: &KeyFftPlan,
    bin_pitch: &[i8; KEY_FRAME_SIZE / 2],
    real: &mut [f64; KEY_FRAME_SIZE],
    imag: &mut [f64; KEY_FRAME_SIZE],
    chroma: &mut [f64; 12],
) {
    for i in 0..KEY_FRAME_SIZE {
        real[i] = frame[i] as f64 * plan.hann[i];
        imag[i] = 0.0;
    }
    fft_with_plan(real, imag, plan);
    for bin in 1..KEY_FRAME_SIZE / 2 {
        let pitch = bin_pitch[bin];
        if pitch >= 0 {
            let r = real[bin];
            let im = imag[bin];
            chroma[pitch as usize] += (r * r + im * im).sqrt();
        }
    }
}

pub fn chromagram(samples: &[f32], sample_rate: f64) -> [f64; 12] {
    let plan = key_fft_plan();
    let custom_pitch;
    let bin_pitch = if (sample_rate - ANALYSIS_SAMPLE_RATE as f64).abs() < 1e-6 {
        &plan.bin_pitch_16k
    } else {
        custom_pitch = compute_bin_pitch(sample_rate);
        &custom_pitch
    };
    let mut chroma = [0.0f64; 12];
    let mut real = [0.0f64; KEY_FRAME_SIZE];
    let mut imag = [0.0f64; KEY_FRAME_SIZE];
    let mut start = 0;
    while start + KEY_FRAME_SIZE * 2 <= samples.len() {
        accumulate_two_frames(
            &samples[start..start + KEY_FRAME_SIZE],
            &samples[start + KEY_FRAME_SIZE..start + KEY_FRAME_SIZE * 2],
            plan,
            bin_pitch,
            &mut real,
            &mut imag,
            &mut chroma,
        );
        start += KEY_FRAME_SIZE * 2;
    }
    if start + KEY_FRAME_SIZE <= samples.len() {
        accumulate_one_frame(
            &samples[start..start + KEY_FRAME_SIZE],
            plan,
            bin_pitch,
            &mut real,
            &mut imag,
            &mut chroma,
        );
    }
    chroma
}

fn correlation(a: &[f64; 12], b: &[f64; 12]) -> f64 {
    let mean_a = a.iter().sum::<f64>() / 12.0;
    let mean_b = b.iter().sum::<f64>() / 12.0;
    let (mut numerator, mut variance_a, mut variance_b) = (0.0, 0.0, 0.0);
    for i in 0..12 {
        numerator += (a[i] - mean_a) * (b[i] - mean_b);
        variance_a += (a[i] - mean_a).powi(2);
        variance_b += (b[i] - mean_b).powi(2);
    }
    if variance_a != 0.0 && variance_b != 0.0 {
        numerator / (variance_a * variance_b).sqrt()
    } else {
        0.0
    }
}

pub fn key_from_chroma(chroma: &[f64; 12]) -> Option<MusicalKey> {
    if chroma.iter().all(|value| *value == 0.0) {
        return None;
    }
    let mut best: Option<(f64, usize, bool)> = None;
    for tonic in 0..12 {
        let mut rotated = [0.0f64; 12];
        for (index, value) in rotated.iter_mut().enumerate() {
            *value = chroma[(index + tonic) % 12];
        }
        for (minor, profile) in [(false, &MAJOR_PROFILE), (true, &MINOR_PROFILE)] {
            let score = correlation(&rotated, profile);
            if best.map(|(best_score, _, _)| score > best_score).unwrap_or(true) {
                best = Some((score, tonic, minor));
            }
        }
    }
    best.map(|(_, tonic, minor)| describe_key(tonic, minor))
}

/// Gated integrated loudness (BS.1770 style), port of `estimateIntegratedLoudnessDb`.
struct LoudnessAnalyzer {
    shelves: Vec<(BiquadCoefficients, BiquadState)>,
    passes: Vec<(BiquadCoefficients, BiquadState)>,
    weights: Vec<f64>,
    segments: Vec<f64>,
    step: usize,
}

impl LoudnessAnalyzer {
    fn new(channels: usize) -> Self {
        let rate = ANALYSIS_SAMPLE_RATE as f64;
        let weights = match channels {
            4 => vec![1.0, 1.0, 1.41, 1.41],
            5 => vec![1.0, 1.0, 1.0, 1.41, 1.41],
            6 => vec![1.0, 1.0, 1.0, 0.0, 1.41, 1.41],
            7 => vec![1.0, 1.0, 1.0, 0.0, 1.41, 1.41, 1.41],
            8 => vec![1.0, 1.0, 1.0, 0.0, 1.41, 1.41, 1.41, 1.41],
            _ => vec![1.0; channels],
        };
        Self {
            shelves: (0..channels)
                .map(|_| (BiquadCoefficients::de_man_high_shelf(rate), BiquadState::default()))
                .collect(),
            passes: (0..channels)
                .map(|_| (BiquadCoefficients::de_man_high_pass(rate), BiquadState::default()))
                .collect(),
            weights,
            segments: Vec::new(),
            step: ((ANALYSIS_SAMPLE_RATE as f64 * 0.1).round() as usize).max(1),
        }
    }

    #[inline]
    fn push(&mut self, index: usize, samples: &[f32]) {
        let segment = index / self.step;
        if segment >= self.segments.len() {
            self.segments.resize(segment + 1, 0.0);
        }
        let mut energy = 0.0;
        for (channel, sample) in samples.iter().enumerate() {
            let (shelf, shelf_state) = &mut self.shelves[channel];
            let shelved = shelf_state.process(shelf, *sample as f64);
            let (pass, pass_state) = &mut self.passes[channel];
            let weighted = pass_state.process(pass, shelved);
            energy += self.weights[channel] * weighted * weighted;
        }
        self.segments[segment] += energy;
    }

    fn finish(self, frames: usize) -> Option<f64> {
        const ABSOLUTE_GATE: f64 = -70.0;
        const OFFSET: f64 = -0.691;
        const RELATIVE_GATE: f64 = 10.0;
        let to_db = |energy: f64| OFFSET + 10.0 * energy.log10();
        let block = self.step * 4;
        if frames < block {
            return None;
        }
        let mut blocks = Vec::new();
        let mut start = 0;
        while start + block <= frames {
            let first = start / self.step;
            let energy: f64 = (0..4).map(|offset| self.segments.get(first + offset).copied().unwrap_or(0.0)).sum();
            let mean_square = energy / block as f64;
            if mean_square > 0.0 && mean_square.is_finite() && to_db(mean_square) >= ABSOLUTE_GATE {
                blocks.push(mean_square);
            }
            start += self.step;
        }
        if blocks.is_empty() {
            return None;
        }
        let ungated = to_db(blocks.iter().sum::<f64>() / blocks.len() as f64);
        let relative_gate = ABSOLUTE_GATE.max(ungated - RELATIVE_GATE);
        let gated: Vec<f64> = blocks.into_iter().filter(|energy| to_db(*energy) >= relative_gate).collect();
        if gated.is_empty() {
            return None;
        }
        let loudness = to_db(gated.iter().sum::<f64>() / gated.len() as f64);
        loudness.is_finite().then_some(loudness)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camelot_names_match_renderer() {
        let a_minor = describe_key(9, true);
        assert_eq!(a_minor.camelot, "8A");
        assert_eq!(a_minor.name, "Am");
        let c_major = describe_key(0, false);
        assert_eq!(c_major.camelot, "8B");
    }

    #[test]
    fn tempo_of_click_track() {
        // 120 BPM clicks at 16 kHz: a beat every 8000 samples.
        let mut analyzer = TempoAnalyzer::new(None);
        for index in 0..(16_000 * 30) {
            let phase = index % 8000;
            let value = if phase < 160 { 0.9 } else { 0.0 };
            analyzer.push(value);
        }
        let tempo = analyzer.finish().expect("tempo");
        assert_eq!(tempo.round(), 120.0);
    }

    #[test]
    fn peaks_are_normalised() {
        let mut analyzer = PeakAnalyzer::default();
        for index in 0..16_000 {
            analyzer.push(if index == 8000 { -0.5 } else { 0.1 });
        }
        let peaks = analyzer.finish(16_000, 1.0, ANALYSIS_SAMPLE_RATE);
        assert_eq!(peaks.len(), 20);
        assert!(peaks.iter().any(|peak| (*peak + 1.0).abs() < 1e-6));
    }

    #[test]
    fn analyze_bytes_decodes_in_memory_wav() {
        let sample_rate = 16_000u32;
        let frames = sample_rate as usize;
        let data_len = (frames * 2) as u32;
        let mut wav = Vec::with_capacity(44 + data_len as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        for i in 0..frames {
            let sample = (2.0 * std::f64::consts::PI * 440.0 * i as f64 / sample_rate as f64).sin();
            wav.extend_from_slice(&((sample * 16_000.0) as i16).to_le_bytes());
        }
        let cancel = AtomicBool::new(false);
        let result = analyze_bytes(
            wav,
            None,
            AnalysisOptions {
                peaks: true,
                bpm: false,
                key: false,
                loudness: true,
                fallback_duration: 1.0,
            },
            &cancel,
        )
        .unwrap();
        assert!((result.duration - 1.0).abs() < 0.05);
        assert_eq!(result.peaks.as_ref().unwrap().len(), 20);
        assert!(result.loudness_db.is_some());
    }
}
