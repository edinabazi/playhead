//! Streaming sample-rate conversion over rubato, for interleaved `f32` audio of any length.

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Adjustable,
    Async, FixedAsync, Indexing, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};

use crate::error::{CoreError, Result};

const CHUNK_FRAMES: usize = 1024;

/// Converts an interleaved stream between sample rates. Input may arrive in chunks of any size;
/// output is appended to the caller's buffer. The resampler's start-up delay is trimmed so output
/// frame N lines up with input frame N * ratio.
pub struct StreamResampler {
    inner: Option<Async<f32>>,
    channels: usize,
    ratio: f64,
    pending: Vec<f32>,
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

    /// Like `new`, with an arbitrary ratio (output frames per input frame).
    pub fn with_ratio(ratio: f64, channels: usize, max_relative: f64) -> Result<Self> {
        if !ratio.is_finite() || ratio <= 0.0 {
            return Err(CoreError::Other(format!("Invalid resampling ratio {ratio}")));
        }
        let channels = channels.max(1);
        let inner = if ratio == 1.0 && max_relative <= 1.0 {
            None
        } else {
            let parameters = SincInterpolationParameters {
                sinc_len: 128,
                f_cutoff: Some(0.95),
                interpolation: SincInterpolationType::Cubic,
                oversampling_factor: 128,
                window: WindowFunction::BlackmanHarris2,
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
            scratch: Vec::new(),
            delay_to_trim,
            input_frames_total: 0,
            output_frames_total: 0,
        })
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
        self.pending.len() / self.channels
    }

    pub fn process(&mut self, input: &[f32], output: &mut Vec<f32>) -> Result<()> {
        self.input_frames_total += (input.len() / self.channels) as u64;
        let Some(inner) = self.inner.as_mut() else {
            output.extend_from_slice(input);
            self.output_frames_total += (input.len() / self.channels) as u64;
            return Ok(());
        };
        self.pending.extend_from_slice(input);
        loop {
            let needed = inner.input_frames_next();
            if self.pending.len() / self.channels < needed {
                break;
            }
            Self::run(
                inner,
                self.channels,
                &self.pending[..needed * self.channels],
                needed,
                None,
                &mut self.scratch,
                output,
                &mut self.delay_to_trim,
                &mut self.output_frames_total,
            )?;
            self.pending.drain(..needed * self.channels);
        }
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
            let available = (self.pending.len() / self.channels).min(needed);
            let mut chunk = vec![0.0f32; needed * self.channels];
            chunk[..available * self.channels]
                .copy_from_slice(&self.pending[..available * self.channels]);
            self.pending.drain(..available * self.channels);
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
        Ok(())
    }

    /// Clears buffered audio, e.g. after a seek.
    pub fn reset(&mut self) {
        self.pending.clear();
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
