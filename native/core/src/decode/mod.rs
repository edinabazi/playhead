//! Streaming audio decoding. Every consumer (analysis, playback) reads a file through
//! `AudioFile`, which yields interleaved `f32` frames of the presented stream (encoder delay and
//! padding removed) and supports sample-accurate seeks.

mod gapless;
mod symphonia;
#[cfg(test)]
mod test_media;
#[cfg(test)]
mod tests;
mod wav;

use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;

use ::symphonia::core::formats::probe::Hint;
use ::symphonia::core::formats::FormatOptions;
use ::symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use ::symphonia::core::meta::MetadataOptions;

use self::symphonia::SymphoniaStream;
use crate::dsd::{self, DsdDecoder, DsdOutput};
use crate::error::{CoreError, Result};
use gapless::Mp4Gapless;

pub use wav::transcode_to_wav;

enum DecodeBackend {
    Symphonia(SymphoniaStream),
    Dsd(DsdDecoder),
}

pub struct AudioFile {
    backend: DecodeBackend,
    /// Rate of the frames `next_chunk` returns (the DoP carrier rate while DoP is on).
    pub sample_rate: u32,
    pub channels: usize,
    /// Bits per sample reported by the source container/codec (16, 24, 32, or 1 for DSD).
    pub bits_per_sample: Option<u8>,
    /// True when the backing file is 1-bit DSD (`.dsf` / `.dff`).
    pub is_dsd: bool,
    /// Native DSD rate label (e.g. `"DSD64"`) when `is_dsd` is true.
    pub dsd_rate_label: Option<&'static str>,
    /// Duration in seconds when the container states it.
    pub duration: Option<f64>,
    /// Number of playable frames (at `sample_rate`) when the container states it.
    pub num_frames: Option<u64>,
    /// Source position, in frames (relative to `cue_start_seconds`), of the next frame `next_chunk` returns.
    position_frames: u64,
    /// Optional CUE sheet track bounds (absolute seconds in the backing file).
    cue_start_seconds: f64,
    cue_end_seconds: Option<f64>,
}

impl AudioFile {
    pub fn open(path: &Path) -> Result<Self> {
        let extension = path.extension().and_then(|value| value.to_str());
        if dsd::is_dsd_extension(extension) {
            return Self::from_dsd(DsdDecoder::open_file(path)?);
        }
        let mut file = File::open(path)?;
        let mut head = [0u8; 8];
        let mp4 = match file.read_exact(&mut head) {
            Ok(()) if gapless::is_mp4(&head) => gapless::probe(&mut File::open(path)?),
            _ => None,
        };
        Self::open_source(Box::new(File::open(path)?), extension, mp4)
    }

    /// Opens an in-memory audio buffer (used by Memory Play and downloaded remote audio).
    pub fn open_bytes(bytes: Vec<u8>, extension: Option<&str>) -> Result<Self> {
        if dsd::is_dsd_extension(extension)
            || bytes.starts_with(b"DSD ")
            || (bytes.len() >= 12 && &bytes[0..4] == b"FRM8" && &bytes[8..12] == b"DSD ")
        {
            return Self::from_dsd(DsdDecoder::open_bytes(bytes)?);
        }
        let mp4 = gapless::is_mp4(&bytes)
            .then(|| gapless::probe(&mut Cursor::new(&bytes[..])))
            .flatten();
        Self::open_source(Box::new(Cursor::new(bytes)), extension, mp4)
    }

    /// Opens an HTTP or HTTPS audio stream (seekable via Range or live sequential stream).
    pub fn open_url(
        url: &str,
        headers: Vec<(String, String)>,
        extension: Option<&str>,
    ) -> Result<Self> {
        let source = crate::stream::HttpMediaSource::open(url.to_string(), headers)?;
        let inferred = extension.or_else(|| extension_from_url(url));
        Self::open_source(Box::new(source), inferred, None)
    }

    fn from_dsd(dsd: DsdDecoder) -> Result<Self> {
        let duration =
            (dsd.info.duration.is_finite() && dsd.info.duration > 0.0).then_some(dsd.info.duration);
        Ok(Self {
            sample_rate: dsd.sample_rate(),
            channels: dsd.info.channels,
            bits_per_sample: Some(1),
            is_dsd: true,
            dsd_rate_label: Some(dsd.info.rate_label()),
            duration,
            num_frames: Some(dsd.total_frames()),
            backend: DecodeBackend::Dsd(dsd),
            position_frames: 0,
            cue_start_seconds: 0.0,
            cue_end_seconds: None,
        })
    }

    fn open_source(
        source: Box<dyn MediaSource>,
        extension: Option<&str>,
        mp4: Option<Mp4Gapless>,
    ) -> Result<Self> {
        let mss = MediaSourceStream::new(
            source,
            MediaSourceStreamOptions {
                buffer_len: 256 * 1024,
            },
        );
        let mut hint = Hint::new();
        if let Some(extension) = extension {
            hint.with_extension(&extension.trim_start_matches('.').to_ascii_lowercase());
        }
        let format = ::symphonia::default::get_probe()
            .probe(
                &hint,
                mss,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|error| CoreError::Unsupported(error.to_string()))?;
        let (stream, info) = SymphoniaStream::open(format, mp4)?;
        Ok(Self {
            backend: DecodeBackend::Symphonia(stream),
            sample_rate: info.sample_rate,
            channels: info.channels,
            bits_per_sample: info.bits_per_sample,
            is_dsd: false,
            dsd_rate_label: None,
            duration: info.duration,
            num_frames: info.num_frames,
            position_frames: 0,
            cue_start_seconds: 0.0,
            cue_end_seconds: None,
        })
    }

    /// Restricts playback and seeking to a CUE track slice `[start, end)` within the backing
    /// file, and moves the decoder to the slice's first frame.
    pub fn set_cue_bounds(&mut self, start: Option<f64>, end: Option<f64>) {
        let start = start.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(0.0);
        let end = end.filter(|v| v.is_finite() && *v > start);
        let previous_start = self.cue_start_seconds;
        self.cue_start_seconds = start;
        self.cue_end_seconds = end;
        if let Some(end_s) = end {
            self.duration = Some((end_s - start).max(0.0));
        } else if let Some(total) = self.duration {
            self.duration = Some((total + previous_start - start).max(0.0));
        }
        // Until the first seek the decoder sits at the start of the file; without this the
        // slice's first chunk would come from there. A failed seek surfaces on the next read.
        if start != previous_start || self.position_frames != 0 {
            self.position_frames = u64::MAX;
            if self.seek(0.0).is_err() {
                self.position_frames = 0;
            }
        }
    }

    /// Seconds of the next frame `next_chunk` will return (relative to `cue_start_seconds`).
    pub fn position_seconds(&self) -> f64 {
        self.position_frames as f64 / self.sample_rate as f64
    }

    /// Decodes the next chunk into `out` as interleaved samples. Returns the number of frames
    /// written, or `None` at the end of the stream (or CUE slice end).
    pub fn next_chunk(&mut self, out: &mut Vec<f32>) -> Result<Option<usize>> {
        let remaining_cue_frames = self.cue_end_seconds.map(|end_s| {
            let max_frames = ((end_s - self.cue_start_seconds).max(0.0) * self.sample_rate as f64)
                .round() as u64;
            max_frames.saturating_sub(self.position_frames) as usize
        });
        if remaining_cue_frames == Some(0) {
            return Ok(None);
        }
        let written = match &mut self.backend {
            DecodeBackend::Dsd(dsd) => dsd.next_chunk(out)?,
            DecodeBackend::Symphonia(stream) => stream.next_chunk(out, &mut self.channels)?,
        };
        let Some(written) = written else {
            return Ok(None);
        };
        let final_written = match remaining_cue_frames {
            Some(cap) if written > cap => {
                out.truncate(cap * self.channels);
                cap
            }
            _ => written,
        };
        if final_written == 0 {
            return Ok(None);
        }
        self.position_frames += final_written as u64;
        Ok(Some(final_written))
    }

    /// Seeks to `seconds` (relative to `cue_start_seconds`) and returns the position the next chunk starts at.
    pub fn seek(&mut self, seconds: f64) -> Result<f64> {
        let rel = if seconds.is_finite() {
            seconds.max(0.0)
        } else {
            0.0
        };
        let abs = self.cue_start_seconds + rel;
        if abs == 0.0 && self.position_frames == 0 {
            return Ok(0.0);
        }
        let actual_abs = match &mut self.backend {
            DecodeBackend::Dsd(dsd) => dsd.seek(abs)?,
            DecodeBackend::Symphonia(stream) => stream.seek(abs)?,
        };
        let actual_rel = (actual_abs - self.cue_start_seconds).max(0.0);
        self.position_frames = (actual_rel * self.sample_rate as f64).round().max(0.0) as u64;
        Ok(actual_rel)
    }

    /// The DoP carrier rate this file would play at (DSD64 → 176.4 kHz, DSD128 → 352.8 kHz,
    /// DSD256 → 705.6 kHz), or `None` for a PCM file.
    pub fn dop_sample_rate(&self) -> Option<u32> {
        match &self.backend {
            DecodeBackend::Dsd(dsd) => Some(dsd.info.dop_sample_rate()),
            DecodeBackend::Symphonia(_) => None,
        }
    }

    /// True while a DSD file yields DoP words instead of decimated PCM.
    pub fn is_dop(&self) -> bool {
        matches!(&self.backend, DecodeBackend::Dsd(dsd) if dsd.output() == DsdOutput::Dop)
    }

    /// Switches a DSD file between DoP (`true`) and decimated PCM (`false`), keeping the playback
    /// position. Updates `sample_rate` and `num_frames` to the new mode. Returns false (and
    /// changes nothing) for a PCM file.
    ///
    /// In DoP mode each sample is a 24-bit DoP word as `f32` (see `dsd::dop_word_to_f32`): it must
    /// reach the DAC bit-exact, with no volume, EQ, dither, resampling or mixing on the way.
    pub fn set_dop(&mut self, enabled: bool) -> bool {
        let DecodeBackend::Dsd(dsd) = &mut self.backend else {
            return false;
        };
        let seconds = self.position_frames as f64 / self.sample_rate as f64;
        dsd.set_output(if enabled {
            DsdOutput::Dop
        } else {
            DsdOutput::Pcm
        });
        self.sample_rate = dsd.sample_rate();
        self.num_frames = Some(dsd.total_frames());
        self.position_frames = (seconds * self.sample_rate as f64).round() as u64;
        true
    }

    /// Restarts the DoP marker sequence (call when opening a new output stream).
    pub fn reset_dop_marker(&mut self) {
        if let DecodeBackend::Dsd(dsd) = &mut self.backend {
            dsd.reset_dop_marker();
        }
    }

    /// Appends `frames` frames of DoP idle signal (DSD silence carrying the continuing marker
    /// sequence) to `out`, to keep a DoP DAC locked through pauses and gaps. Returns false for a
    /// PCM file.
    pub fn fill_dop_silence(&mut self, frames: usize, out: &mut Vec<f32>) -> bool {
        match &mut self.backend {
            DecodeBackend::Dsd(dsd) => {
                dsd.dop_silence(frames, out);
                true
            }
            DecodeBackend::Symphonia(_) => false,
        }
    }
}

/// Maps a decoded packet with an unexpected channel count onto the stream's channel layout.
fn remix_in_place(samples: &mut Vec<f32>, from: usize, to: usize) {
    if from == 0 || to == 0 {
        return;
    }
    let frames = samples.len() / from;
    let mut remixed = vec![0.0f32; frames * to];
    for frame in 0..frames {
        let input = &samples[frame * from..frame * from + from];
        let output = &mut remixed[frame * to..frame * to + to];
        if from == 1 {
            output.fill(input[0]);
        } else if to == 1 {
            output[0] = input.iter().sum::<f32>() / from as f32;
        } else {
            for (channel, value) in output.iter_mut().enumerate() {
                *value = input[channel.min(from - 1)];
            }
        }
    }
    *samples = remixed;
}

/// Extracts a file extension hint from an HTTP(S) URL path (ignoring query strings).
fn extension_from_url(url: &str) -> Option<&str> {
    let without_query = url.split(['?', '#']).next()?;
    let last_segment = without_query.rsplit('/').next()?;
    let dot = last_segment.rfind('.')?;
    let ext = &last_segment[dot + 1..];
    if (1..=6).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) {
        Some(ext)
    } else {
        None
    }
}

/// Decodes `path` from start to end, handing each chunk to `on_chunk`. Used by analysis.
pub fn decode_all(
    path: &Path,
    mut on_chunk: impl FnMut(&[f32], usize) -> bool,
) -> Result<AudioFile> {
    let mut file = AudioFile::open(path)?;
    let mut buffer = Vec::new();
    while let Some(_frames) = file.next_chunk(&mut buffer)? {
        if !on_chunk(&buffer, file.channels) {
            return Err(CoreError::Cancelled);
        }
    }
    Ok(file)
}
