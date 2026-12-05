//! Native DSD (Direct Stream Digital) support for `.dsf` (DSD Stream File) and `.dff` (DSDIFF):
//! header parsing, a streaming 1-bit → PCM decimator, and DoP v1.1 (DSD over PCM) output.
//!
//! In PCM mode every DSD rate (DSD64 2.8224 MHz up to DSD512) is decimated to 88.2 kHz (96 kHz
//! for the 48 kHz family) through one long linear-phase filter (see `filter`) that keeps 0–20 kHz
//! flat and removes the modulator's ultrasonic noise before it can fold into the audio band.
//!
//! In DoP mode the decoder hands out the untouched bitstream packed into 24-bit PCM words at the
//! DSD rate / 16 (see `dop`), for a DoP-capable DAC to unpack.

mod dop;
mod filter;
mod header;
mod reader;
#[cfg(test)]
pub(crate) mod tests;

use std::fs::File;
use std::io::Cursor;
use std::path::Path;

pub use dop::{dop_word, dop_word_to_f32, f32_to_dop_word, DOP_MARKER_FIRST, DOP_MARKER_SECOND};
pub use header::{probe_file, probe_reader};

use crate::error::Result;
use dop::MarkerSequence;
use reader::{ChannelReader, ReadSeek, SILENCE};

/// Frames decoded per `next_chunk` call.
const CHUNK_FRAMES: u64 = 1024;
/// DSD bits carried per channel in one DoP frame.
const DOP_BITS_PER_FRAME: u64 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DsdFormat {
    Dsf,
    Dff,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DsdInfo {
    pub format: DsdFormat,
    /// DSD 1-bit sample clock in Hz (e.g., 2_822_400 for DSD64, 5_644_800 for DSD128).
    pub dsd_sample_rate: u32,
    /// Decimated PCM output sample rate in Hz: 88.2 kHz for every 44.1 kHz-family DSD rate.
    pub pcm_sample_rate: u32,
    pub channels: usize,
    /// Total 1-bit samples per channel.
    pub total_dsd_samples: u64,
    /// Duration in seconds.
    pub duration: f64,
    /// Byte offset of raw DSD audio data in the file.
    pub data_offset: u64,
    /// Length of raw DSD audio data in bytes.
    pub data_size: u64,
    /// DSF interleave block size per channel in bytes (e.g., 4096); `1` for byte-interleaved DFF.
    pub block_size_per_channel: usize,
    /// True for DSF LSB-first bit ordering; false for MSB-first (DFF / DSF MSB).
    pub lsb_first: bool,
    /// Optional byte offset of trailing ID3v2 tag (DSF only).
    pub id3_offset: Option<u64>,
}

impl DsdInfo {
    /// Human-readable DSD rate label (`"DSD64"`, `"DSD128"`, `"DSD256"`, `"DSD512"`).
    pub fn rate_label(&self) -> &'static str {
        let multiple = (self.dsd_sample_rate as f64 / 44_100.0).round() as u32;
        match multiple {
            0..=96 => "DSD64",
            97..=192 => "DSD128",
            193..=384 => "DSD256",
            _ => "DSD512",
        }
    }

    /// 1-bit samples per PCM output sample (32 for DSD64, 64 for DSD128, 128 for DSD256, ...).
    pub fn decimation(&self) -> usize {
        decimation_for_rate(self.dsd_sample_rate)
    }

    /// PCM frames the decimator produces.
    pub fn pcm_frames(&self) -> u64 {
        self.total_dsd_samples / self.decimation() as u64
    }

    /// DoP carrier rate: DSD64 → 176.4 kHz, DSD128 → 352.8 kHz, DSD256 → 705.6 kHz.
    pub fn dop_sample_rate(&self) -> u32 {
        self.dsd_sample_rate / DOP_BITS_PER_FRAME as u32
    }

    /// DoP frames the file holds.
    pub fn dop_frames(&self) -> u64 {
        self.total_dsd_samples / DOP_BITS_PER_FRAME
    }
}

/// Decimation factor for a DSD rate: 32 × the rate's multiple of DSD64 (rounded to a power of
/// two, so the 48 kHz family maps the same way), clamped to DSD64..DSD512.
pub(crate) fn decimation_for_rate(dsd_sample_rate: u32) -> usize {
    let multiple = (dsd_sample_rate as f64 / 2_822_400.0).max(1.0);
    let shift = multiple.log2().round().clamp(0.0, 4.0) as u32;
    32 << shift
}

/// PCM output rate for a DSD rate (88.2 kHz, or 96 kHz for the 48 kHz family).
pub(crate) fn pcm_rate_for(dsd_sample_rate: u32) -> u32 {
    (dsd_sample_rate / decimation_for_rate(dsd_sample_rate) as u32).max(1)
}

/// True when a file extension indicates a DSD audio container (`.dsf` or `.dff`).
pub fn is_dsd_extension(ext: Option<&str>) -> bool {
    matches!(
        ext.map(|s| s.trim_start_matches('.').to_ascii_lowercase())
            .as_deref(),
        Some("dsf" | "dff")
    )
}

/// What `DsdDecoder::next_chunk` produces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DsdOutput {
    /// Decimated PCM at `DsdInfo::pcm_sample_rate`.
    Pcm,
    /// DoP words at `DsdInfo::dop_sample_rate` (see the `dop` module docs).
    Dop,
}

/// Streaming DSD decoder yielding interleaved `f32` frames, either decimated PCM or DoP words.
pub struct DsdDecoder {
    reader: Box<dyn ReadSeek>,
    pub info: DsdInfo,
    output: DsdOutput,
    /// Next frame `next_chunk` returns, in the current output's frames.
    frame_pos: u64,
    /// Per-channel MSB-first DSD bytes. In PCM mode, between chunks, this holds the filter
    /// history: the window of the next frame minus its newest `decimation / 8` bytes.
    channel_bytes: Vec<Vec<u8>>,
    /// False after opening or seeking, so the next PCM chunk re-reads its whole filter window
    /// from the file (including the bytes before the seek point) instead of trusting `channel_bytes`.
    history_valid: bool,
    bytes: ChannelReader,
    markers: MarkerSequence,
}

impl DsdDecoder {
    pub fn open_file(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        Self::from_reader(Box::new(file))
    }

    pub fn open_bytes(bytes: Vec<u8>) -> Result<Self> {
        Self::from_reader(Box::new(Cursor::new(bytes)))
    }

    fn from_reader(mut reader: Box<dyn ReadSeek>) -> Result<Self> {
        let info = probe_reader(&mut *reader)?;
        let channel_bytes = vec![Vec::new(); info.channels];
        Ok(Self {
            reader,
            info,
            output: DsdOutput::Pcm,
            frame_pos: 0,
            channel_bytes,
            history_valid: false,
            bytes: ChannelReader::default(),
            markers: MarkerSequence::default(),
        })
    }

    pub fn output(&self) -> DsdOutput {
        self.output
    }

    /// Switches between decimated PCM and DoP, keeping the playback position (in seconds).
    pub fn set_output(&mut self, output: DsdOutput) {
        if output == self.output {
            return;
        }
        let seconds = self.position_seconds();
        self.output = output;
        let frame = (seconds * self.sample_rate() as f64).round() as u64;
        self.frame_pos = frame.min(self.total_frames());
        self.history_valid = false;
    }

    /// Sample rate of what `next_chunk` currently produces.
    pub fn sample_rate(&self) -> u32 {
        match self.output {
            DsdOutput::Pcm => self.info.pcm_sample_rate,
            DsdOutput::Dop => self.info.dop_sample_rate(),
        }
    }

    /// Total frames in the current output mode.
    pub fn total_frames(&self) -> u64 {
        match self.output {
            DsdOutput::Pcm => self.info.pcm_frames(),
            DsdOutput::Dop => self.info.dop_frames(),
        }
    }

    pub fn position_seconds(&self) -> f64 {
        self.frame_pos as f64 / self.sample_rate() as f64
    }

    /// Seeks to `seconds`. The DoP marker sequence carries on from where it was.
    pub fn seek(&mut self, seconds: f64) -> Result<f64> {
        let clamped = if seconds.is_finite() {
            seconds.clamp(0.0, self.info.duration)
        } else {
            0.0
        };
        let target_frame = (clamped * self.sample_rate() as f64).round() as u64;
        self.frame_pos = target_frame.min(self.total_frames());
        self.history_valid = false;
        Ok(self.position_seconds())
    }

    /// Restarts the DoP marker sequence at 0x05 (for a new output stream).
    pub fn reset_dop_marker(&mut self) {
        self.markers.reset();
    }

    /// Appends `frames` frames of DoP idle signal (DSD silence with continuing markers) to `out`,
    /// for an output stage that must keep a DoP DAC locked through pauses, gaps or underruns.
    pub fn dop_silence(&mut self, frames: usize, out: &mut Vec<f32>) {
        out.reserve(frames * self.info.channels);
        for _ in 0..frames {
            let sample = dop_word_to_f32(dop_word(self.markers.next(), SILENCE, SILENCE));
            out.extend(std::iter::repeat_n(sample, self.info.channels));
        }
    }

    /// Decodes up to 1024 frames into `out` (interleaved `f32`, replacing its contents), returning
    /// the frame count, or `None` at the end of the stream.
    pub fn next_chunk(&mut self, out: &mut Vec<f32>) -> Result<Option<usize>> {
        let total = self.total_frames();
        if self.frame_pos >= total {
            return Ok(None);
        }
        let frames = (total - self.frame_pos).min(CHUNK_FRAMES) as usize;
        out.clear();
        out.reserve(frames * self.info.channels);
        match self.output {
            DsdOutput::Pcm => self.decode_pcm(frames, out)?,
            DsdOutput::Dop => self.pack_dop(frames, out)?,
        }
        self.frame_pos += frames as u64;
        Ok(Some(frames))
    }

    fn decode_pcm(&mut self, frames: usize, out: &mut Vec<f32>) -> Result<()> {
        let lut = filter::lut(self.info.decimation());
        let window = lut.window_bytes();
        let step = self.info.decimation() / 8;
        // Output frame k is centred on DSD byte k·step: its window spans `lookahead` frames of
        // bytes either side, which compensates the filter's group delay exactly.
        let lookahead = (window / step / 2) as i64;
        let pos = self.frame_pos as i64;
        if self.history_valid {
            let start = (pos + lookahead - 1) * step as i64;
            self.bytes.read(
                &mut *self.reader,
                &self.info,
                start,
                frames * step,
                &mut self.channel_bytes,
            )?;
        } else {
            for buf in &mut self.channel_bytes {
                buf.clear();
            }
            let start = (pos - lookahead) * step as i64;
            let count = window - step + frames * step;
            self.bytes.read(
                &mut *self.reader,
                &self.info,
                start,
                count,
                &mut self.channel_bytes,
            )?;
        }
        for frame in 0..frames {
            let at = frame * step;
            for bytes in &self.channel_bytes {
                out.push(lut.filter(&bytes[at..at + window]).clamp(-1.0, 1.0));
            }
        }
        for buf in &mut self.channel_bytes {
            buf.drain(..frames * step);
        }
        self.history_valid = true;
        Ok(())
    }

    fn pack_dop(&mut self, frames: usize, out: &mut Vec<f32>) -> Result<()> {
        for buf in &mut self.channel_bytes {
            buf.clear();
        }
        let start = self.frame_pos as i64 * 2;
        self.bytes.read(
            &mut *self.reader,
            &self.info,
            start,
            frames * 2,
            &mut self.channel_bytes,
        )?;
        for frame in 0..frames {
            let marker = self.markers.next();
            for bytes in &self.channel_bytes {
                let word = dop_word(marker, bytes[frame * 2], bytes[frame * 2 + 1]);
                out.push(dop_word_to_f32(word));
            }
        }
        // DoP keeps no filter history; a later switch to PCM must re-read its window.
        self.history_valid = false;
        Ok(())
    }
}
