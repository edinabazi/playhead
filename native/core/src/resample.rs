//! Streaming sample-rate conversion over rubato, for interleaved `f32` audio of any length.

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Adjustable,
    Async, FixedAsync, Indexing, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

const CHUNK_FRAMES: usize = 1024;

/// Resampler filter precision when sample-rate conversion is needed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResamplerQuality {
    /// 128-tap Blackman-Harris sinc (fast, transparent).
    #[default]
    Standard,
    /// 256-tap Blackman-Harris2 sinc with 256x oversampling (audiophile steep stopband).
    High,
}

impl ResamplerQuality {
    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::High => "High",
        }
    }
}

/// Converts an interleaved stream between sample rates. Input may arrive in chunks of any size;
/// output is appended to the caller's buffer. The resampler's start-up delay is trimmed so output
/// frame N lines up with input frame N * ratio.
pub struct StreamResampler {
    inner: Option<Async<f32>>,
    channels: usize,
    ratio: f64,
    pending: Vec<f32>,
    pending_offset: usize,
    scratch: Vec<f32>,
    delay_to_trim: usize,
    input_frames_total: u64,
    output_frames_total: u64,
}

impl StreamResampler {
    /// `max_relative` is how far `set_ratio` may later move the ratio (1.0 for fixed ratios).
    pub fn new(input_rate: u32, output_rate: u32, channels: usize, max_relative: f64) -> Result<Self> {
        Self::with_ratio(output_rate as f64 / input_rate as f64, channels, max_relative)
    }

    /// Lighter sinc settings for offline audio analysis (waveform, BPM, key, loudness), where
    /// audiophile playback stopband attenuation is unnecessary and throughput matters.
    pub fn new_fast(input_rate: u32, output_rate: u32, channels: usize) -> Result<Self> {
        let ratio = output_rate as f64 / input_rate as f64;
        if !ratio.is_finite() || ratio <= 0.0 {
            return Err(CoreError::Other(format!("Invalid resampling ratio {ratio}")));
        }
        let channels = channels.max(1);
        let inner = if (ratio - 1.0).abs() < 1e-12 {
            None
        } else {
            let parameters = SincInterpolationParameters {
                sinc_len: 24,
                f_cutoff: Some(0.90),
                interpolation: SincInterpolationType::Linear,
                oversampling_factor: 64,
                window: WindowFunction::Hann,
            };
            Some(
                Async::<f32>::new_sinc(
                    ratio,
                    1.0,
                    &parameters,
                    CHUNK_FRAMES,
                    channels,
                    FixedAsync::Input,
                )
                .map_err(|error| CoreError::Other(error.to_string()))?,
            )
        };
        let delay_to_trim = inner.as_ref().map(|resampler| resampler.output_delay()).unwrap_or(0);
        Ok(Self {
            inner,
            channels,
            ratio,
            pending: Vec::with_capacity(CHUNK_FRAMES * channels * 2),
            pending_offset: 0,
            scratch: Vec::new(),
            delay_to_trim,
            input_frames_total: 0,
            output_frames_total: 0,
        })
    }

    /// Like `new`, with an arbitrary ratio (output frames per input frame).
    pub fn with_ratio(ratio: f64, channels: usize, max_relative: f64) -> Result<Self> {
        Self::with_ratio_quality(ratio, channels, max_relative, ResamplerQuality::Standard)
    }

    /// Like `with_ratio`, selecting either Standard (128-tap) or High (256-tap) sinc precision.
    pub fn with_ratio_quality(
        ratio: f64,
        channels: usize,
        max_relative: f64,
        quality: ResamplerQuality,
    ) -> Result<Self> {
        if !ratio.is_finite() || ratio <= 0.0 {
            return Err(CoreError::Other(format!("Invalid resampling ratio {ratio}")));
        }
        let channels = channels.max(1);
        let inner = if (ratio - 1.0).abs() < 1e-12 && max_relative <= 1.0 {
            None
        } else {
            let parameters = match quality {
                ResamplerQuality::Standard => SincInterpolationParameters {
                    sinc_len: 128,
                    f_cutoff: Some(0.95),
                    interpolation: SincInterpolationType::Cubic,
                    oversampling_factor: 128,
                    window: WindowFunction::BlackmanHarris2,
                },
                ResamplerQuality::High => SincInterpolationParameters {
                    sinc_len: 256,
                    f_cutoff: Some(0.96),
                    interpolation: SincInterpolationType::Cubic,
                    oversampling_factor: 256,
                    window: WindowFunction::BlackmanHarris2,
                },
            };
            Some(
                Async::<f32>::new_sinc(
                    ratio,
                    max_relative.max(1.0),
                    &parameters,
                    CHUNK_FRAMES,
                    channels,
                    FixedAsync::Input,
                )
                .map_err(|error| CoreError::Other(error.to_string()))?,
            )
        };
        let delay_to_trim = inner.as_ref().map(|resampler| resampler.output_delay()).unwrap_or(0);
        Ok(Self {
            inner,
            channels,
            ratio,
            pending: Vec::with_capacity(CHUNK_FRAMES * channels * 2),
            pending_offset: 0,
            scratch: Vec::new(),
            delay_to_trim,
            input_frames_total: 0,
            output_frames_total: 0,
        })
    }

    /// True when the resampler is a bit-exact passthrough (no sample-rate conversion).
    pub fn is_bypassed(&self) -> bool {
        self.inner.is_none()
    }

    pub fn ratio(&self) -> f64 {
        self.ratio
    }

    /// Changes the conversion ratio (output rate / input rate) for subsequent input.
    pub fn set_ratio(&mut self, ratio: f64) -> Result<()> {
        if (ratio - self.ratio).abs() < 1e-12 {
            return Ok(());
        }
        self.ratio = ratio;
        match self.inner.as_mut() {
            Some(inner) => inner
                .set_resample_ratio(ratio, false)
                .map_err(|error| CoreError::Other(error.to_string())),
            None => Err(CoreError::Other("Fixed resampler cannot change ratio".into())),
        }
    }

    /// Frames waiting in the resampler that have not produced output yet.
    pub fn pending_frames(&self) -> usize {
        (self.pending.len() - self.pending_offset) / self.channels
    }

    fn compact_pending(&mut self) {
        if self.pending_offset == 0 {
            return;
        }
        if self.pending_offset >= self.pending.len() {
            self.pending.clear();
            self.pending_offset = 0;
        } else if self.pending_offset >= CHUNK_FRAMES * self.channels * 2 {
            self.pending.copy_within(self.pending_offset.., 0);
            self.pending.truncate(self.pending.len() - self.pending_offset);
            self.pending_offset = 0;
        }
    }

    pub fn process(&mut self, input: &[f32], output: &mut Vec<f32>) -> Result<()> {
        self.input_frames_total += (input.len() / self.channels) as u64;
        if self.inner.is_none() {
            output.extend_from_slice(input);
            self.output_frames_total += (input.len() / self.channels) as u64;
            return Ok(());
        }
        self.compact_pending();
        self.pending.extend_from_slice(input);
        if let Some(inner) = self.inner.as_mut() {
            loop {
                let needed = inner.input_frames_next();
                let available = (self.pending.len() - self.pending_offset) / self.channels;
                if available < needed {
                    break;
                }
                let start = self.pending_offset;
                let end = start + needed * self.channels;
                Self::run(
                    inner,
                    self.channels,
                    &self.pending[start..end],
                    needed,
                    None,
                    &mut self.scratch,
                    output,
                    &mut self.delay_to_trim,
                    &mut self.output_frames_total,
                )?;
                self.pending_offset = end;
            }
        }
        self.compact_pending();
        Ok(())
    }

    /// Pushes the remaining input through, padding with silence, and trims the output so the total
    /// length matches the input length times the ratio.
    pub fn flush(&mut self, output: &mut Vec<f32>) -> Result<()> {
        let Some(inner) = self.inner.as_mut() else {
            return Ok(());
        };
        let expected_total = (self.input_frames_total as f64 * self.ratio).round() as u64;
        let mut guard = 0;
        while self.output_frames_total < expected_total && guard < 64 {
            guard += 1;
            let needed = inner.input_frames_next();
            let remaining = (self.pending.len() - self.pending_offset) / self.channels;
            let available = remaining.min(needed);
            let mut chunk = vec![0.0f32; needed * self.channels];
            let start = self.pending_offset;
            chunk[..available * self.channels]
                .copy_from_slice(&self.pending[start..start + available * self.channels]);
            self.pending_offset += available * self.channels;
            let before = output.len();
            Self::run(
                inner,
                self.channels,
                &chunk,
                needed,
                if available < needed { Some(available) } else { None },
                &mut self.scratch,
                output,
                &mut self.delay_to_trim,
                &mut self.output_frames_total,
            )?;
            if self.output_frames_total > expected_total {
                let extra = (self.output_frames_total - expected_total) as usize;
                let keep = output.len().saturating_sub(extra * self.channels).max(before);
                output.truncate(keep);
                self.output_frames_total = expected_total;
            }
        }
        self.pending.clear();
        self.pending_offset = 0;
        Ok(())
    }

    /// Clears buffered audio, e.g. after a seek.
    pub fn reset(&mut self) {
        self.pending.clear();
        self.pending_offset = 0;
        if let Some(inner) = self.inner.as_mut() {
            inner.reset();
            self.delay_to_trim = inner.output_delay();
        }
        self.input_frames_total = 0;
        self.output_frames_total = 0;
    }

    #[allow(clippy::too_many_arguments)]
    fn run(
        inner: &mut Async<f32>,
        channels: usize,
        input: &[f32],
        frames: usize,
        partial_len: Option<usize>,
        scratch: &mut Vec<f32>,
        output: &mut Vec<f32>,
        delay_to_trim: &mut usize,
        output_total: &mut u64,
    ) -> Result<()> {
        let max_out = inner.output_frames_max();
        scratch.resize(max_out * channels, 0.0);
        let input_adapter = InterleavedSlice::new(input, channels, frames)
            .map_err(|error| CoreError::Other(error.to_string()))?;
        let mut output_adapter = InterleavedSlice::new_mut(&mut scratch[..], channels, max_out)
            .map_err(|error| CoreError::Other(error.to_string()))?;
        let indexing = partial_len.map(|partial_len| Indexing {
            input_offset: 0,
            output_offset: 0,
            partial_len: Some(partial_len),
            active_channels_mask: None,
        });
        let (_read, written) = inner
            .process_into_buffer(&input_adapter, &mut output_adapter, indexing.as_ref())
            .map_err(|error| CoreError::Other(error.to_string()))?;
        let trim = (*delay_to_trim).min(written);
        *delay_to_trim -= trim;
        output.extend_from_slice(&scratch[trim * channels..written * channels]);
        *output_total += (written - trim) as u64;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unity_ratio_is_bit_exact_passthrough() {
        let mut r = StreamResampler::with_ratio_quality(1.0, 2, 1.0, ResamplerQuality::High).unwrap();
        assert!(r.is_bypassed());
        let input = vec![0.123_456f32, -0.654_321, 0.5, -0.25];
        let mut out = Vec::new();
        r.process(&input, &mut out).unwrap();
        r.flush(&mut out).unwrap();
        assert_eq!(out, input);
    }

    #[test]
    fn high_quality_resamples_44100_to_96000_cleanly() {
        let mut r = StreamResampler::with_ratio_quality(
            96_000.0 / 44_100.0,
            2,
            1.0,
            ResamplerQuality::High,
        )
        .unwrap();
        assert!(!r.is_bypassed());
        let frames = 4410;
        let mut input = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let s = (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 44_100.0).sin() * 0.5;
            input.push(s);
            input.push(s);
        }
        let mut out = Vec::new();
        r.process(&input, &mut out).unwrap();
        r.flush(&mut out).unwrap();
        let out_frames = out.len() / 2;
        assert!((out_frames as isize - 9600).abs() <= 4, "got {out_frames} frames");
    }
}
