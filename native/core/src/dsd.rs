//! Native DSD (Direct Stream Digital) parser and streaming PCM decimator for `.dsf` (DSD Stream
//! File) and `.dff` (DSDIFF), plus DoP v1.1 (DSD over PCM) 24-bit frame packing.
//!
//! Decimation converts 1-bit PDM streams (DSD64 2.8224 MHz, DSD128 5.6448 MHz, DSD256 11.2896 MHz)
//! into high-resolution PCM (`f32`) at 1/32 of the DSD bit rate (88.2 / 176.4 / 352.8 kHz) using a
//! symmetric Blackman-windowed low-pass FIR filter (64 DSD bits / 8 bytes per output PCM frame with
//! 32-bit overlap) for clean ultrasonic noise-shaping rejection and sample-accurate seeking.

use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use crate::error::{CoreError, Result};

/// Decimation factor from 1-bit DSD clock to PCM sample rate (2.8224 MHz / 32 = 88.2 kHz).
const DECIMATION: usize = 32;
/// FIR filter length in 1-bit DSD taps (must be a multiple of 8 for byte-lookup acceleration).
const FIR_TAPS: usize = 64;
const FIR_BYTES: usize = FIR_TAPS / 8;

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
    /// Decimated PCM output sample rate in Hz (`dsd_sample_rate / 32`).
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

    pub fn pcm_frames(&self) -> u64 {
        self.total_dsd_samples / DECIMATION as u64
    }
}

/// True when a file extension indicates a DSD audio container (`.dsf` or `.dff`).
pub fn is_dsd_extension(ext: Option<&str>) -> bool {
    matches!(
        ext.map(|s| s.trim_start_matches('.').to_ascii_lowercase())
            .as_deref(),
        Some("dsf" | "dff")
    )
}

/// Probes a file path for DSF or DFF metadata without decoding audio.
pub fn probe_file(path: &Path) -> Result<DsdInfo> {
    let mut file = File::open(path)?;
    probe_reader(&mut file)
}

/// Probes any seekable reader for DSF (`DSD `) or DSDIFF (`FRM8`) headers.
pub fn probe_reader<R: Read + Seek + ?Sized>(reader: &mut R) -> Result<DsdInfo> {
    reader.seek(SeekFrom::Start(0))?;
    let mut magic = [0u8; 4];
    reader.read_exact(&mut magic)?;
    reader.seek(SeekFrom::Start(0))?;
    match &magic {
        b"DSD " => parse_dsf_header(reader),
        b"FRM8" => parse_dff_header(reader),
        _ => Err(CoreError::Unsupported("Not a DSF or DSDIFF file".into())),
    }
}

fn read_u32_le<R: Read + ?Sized>(r: &mut R) -> Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64_le<R: Read + ?Sized>(r: &mut R) -> Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}

fn read_u16_be<R: Read + ?Sized>(r: &mut R) -> Result<u16> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b)?;
    Ok(u16::from_be_bytes(b))
}

fn read_u32_be<R: Read + ?Sized>(r: &mut R) -> Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_be_bytes(b))
}

fn read_u64_be<R: Read + ?Sized>(r: &mut R) -> Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_be_bytes(b))
}

/// Parses Sony DSF (`DSD ` + `fmt ` + `data`) header.
fn parse_dsf_header<R: Read + Seek + ?Sized>(r: &mut R) -> Result<DsdInfo> {
    let mut id = [0u8; 4];
    r.read_exact(&mut id)?;
    if &id != b"DSD " {
        return Err(CoreError::Unsupported("Invalid DSF header".into()));
    }
    let dsd_chunk_size = read_u64_le(r)?;
    if dsd_chunk_size < 28 {
        return Err(CoreError::Unsupported("Truncated DSF chunk".into()));
    }
    let _total_file_size = read_u64_le(r)?;
    let metadata_ptr = read_u64_le(r)?;
    if dsd_chunk_size > 28 {
        r.seek(SeekFrom::Start(dsd_chunk_size))?;
    }

    // `fmt ` chunk
    r.read_exact(&mut id)?;
    if &id != b"fmt " {
        return Err(CoreError::Unsupported("Missing DSF fmt chunk".into()));
    }
    let fmt_start = r.stream_position()? - 4;
    let fmt_size = read_u64_le(r)?;
    if fmt_size < 52 {
        return Err(CoreError::Unsupported("Truncated DSF fmt chunk".into()));
    }
    let _format_version = read_u32_le(r)?;
    let format_id = read_u32_le(r)?;
    if format_id != 0 {
        return Err(CoreError::Unsupported(format!(
            "Unsupported DSF format id {format_id}"
        )));
    }
    let _channel_type = read_u32_le(r)?;
    let channels = read_u32_le(r)? as usize;
    let dsd_sample_rate = read_u32_le(r)?;
    let bits_per_sample = read_u32_le(r)?;
    let total_dsd_samples = read_u64_le(r)?;
    let block_size_per_channel = read_u32_le(r)? as usize;
    let _reserved = read_u32_le(r)?;

    if channels == 0 || dsd_sample_rate < 2_000_000 || block_size_per_channel == 0 {
        return Err(CoreError::Unsupported("Invalid DSF audio parameters".into()));
    }
    r.seek(SeekFrom::Start(fmt_start + fmt_size))?;

    // `data` chunk
    r.read_exact(&mut id)?;
    if &id != b"data" {
        return Err(CoreError::Unsupported("Missing DSF data chunk".into()));
    }
    let data_chunk_size = read_u64_le(r)?;
    let data_offset = r.stream_position()?;
    let data_size = data_chunk_size.saturating_sub(12);
    let pcm_sample_rate = (dsd_sample_rate / DECIMATION as u32).max(1);
    let duration = total_dsd_samples as f64 / dsd_sample_rate as f64;

    Ok(DsdInfo {
        format: DsdFormat::Dsf,
        dsd_sample_rate,
        pcm_sample_rate,
        channels,
        total_dsd_samples,
        duration,
        data_offset,
        data_size,
        block_size_per_channel,
        lsb_first: bits_per_sample == 1,
        id3_offset: (metadata_ptr > 0).then_some(metadata_ptr),
    })
}

/// Parses Philips DSDIFF (`FRM8` / `DSD ` / `PROP` / `DSD `) header (uncompressed DSD).
fn parse_dff_header<R: Read + Seek + ?Sized>(r: &mut R) -> Result<DsdInfo> {
    let mut id = [0u8; 4];
    r.read_exact(&mut id)?;
    if &id != b"FRM8" {
        return Err(CoreError::Unsupported("Invalid DSDIFF header".into()));
    }
    let frm8_size = read_u64_be(r)?;
    let frm8_end = 12u64.saturating_add(frm8_size);
    r.read_exact(&mut id)?;
    if &id != b"DSD " {
        return Err(CoreError::Unsupported("DSDIFF form type is not DSD".into()));
    }

    let mut dsd_sample_rate = 0u32;
    let mut channels = 0usize;
    let mut data_offset = None;
    let mut data_size = 0u64;

    while r.stream_position()? + 12 <= frm8_end {
        let mut chunk_id = [0u8; 4];
        if r.read_exact(&mut chunk_id).is_err() {
            break;
        }
        let chunk_size = read_u64_be(r)?;
        let chunk_data_start = r.stream_position()?;
        let next_chunk = chunk_data_start
            .saturating_add(chunk_size)
            .saturating_add(chunk_size & 1);

        match &chunk_id {
            b"PROP" => {
                let mut prop_type = [0u8; 4];
                r.read_exact(&mut prop_type)?;
                if &prop_type == b"SND " {
                    let prop_end = chunk_data_start.saturating_add(chunk_size);
                    while r.stream_position()? + 12 <= prop_end {
                        let mut sub_id = [0u8; 4];
                        if r.read_exact(&mut sub_id).is_err() {
                            break;
                        }
                        let sub_size = read_u64_be(r)?;
                        let sub_start = r.stream_position()?;
                        match &sub_id {
                            b"FS  " if sub_size >= 4 => {
                                dsd_sample_rate = read_u32_be(r)?;
                            }
                            b"CHNL" if sub_size >= 2 => {
                                channels = read_u16_be(r)? as usize;
                            }
                            b"CMPR" if sub_size >= 4 => {
                                let mut cmpr = [0u8; 4];
                                r.read_exact(&mut cmpr)?;
                                if &cmpr != b"DSD " {
                                    return Err(CoreError::Unsupported(
                                        "Compressed DST DSDIFF files are not supported".into(),
                                    ));
                                }
                            }
                            _ => {}
                        }
                        let sub_next = sub_start
                            .saturating_add(sub_size)
                            .saturating_add(sub_size & 1);
                        r.seek(SeekFrom::Start(sub_next))?;
                    }
                }
            }
            b"DSD " => {
                data_offset = Some(chunk_data_start);
                data_size = chunk_size;
                break;
            }
            _ => {}
        }
        r.seek(SeekFrom::Start(next_chunk))?;
    }

    let Some(data_offset) = data_offset else {
        return Err(CoreError::Unsupported("Missing DSDIFF audio data chunk".into()));
    };
    if channels == 0 || dsd_sample_rate < 2_000_000 {
        return Err(CoreError::Unsupported("Invalid DSDIFF parameters".into()));
    }
    let bytes_per_channel = data_size / channels as u64;
    let total_dsd_samples = bytes_per_channel * 8;
    let pcm_sample_rate = (dsd_sample_rate / DECIMATION as u32).max(1);
    let duration = total_dsd_samples as f64 / dsd_sample_rate as f64;

    Ok(DsdInfo {
        format: DsdFormat::Dff,
        dsd_sample_rate,
        pcm_sample_rate,
        channels,
        total_dsd_samples,
        duration,
        data_offset,
        data_size,
        block_size_per_channel: 1,
        lsb_first: false,
        id3_offset: None,
    })
}

/// Precomputed byte-to-FIR lookup tables: for each of the 8 byte positions in the 64-tap FIR and
/// every possible byte value `0..256`, stores the dot product with the 8 filter taps.
struct FirTables {
    /// `[byte_index][byte_value]` for MSB-first bit ordering.
    msb: [[f32; 256]; FIR_BYTES],
    /// `[byte_index][byte_value]` for LSB-first bit ordering.
    lsb: [[f32; 256]; FIR_BYTES],
}

fn fir_tables() -> &'static FirTables {
    static TABLES: std::sync::OnceLock<FirTables> = std::sync::OnceLock::new();
    TABLES.get_or_init(|| {
        // 64-tap windowed-sinc low-pass filter at fc = 0.0156 * Fs_dsd (~44 kHz @ DSD64)
        // with Blackman window, normalized so unity DC (+1 stream) outputs +1.0 (with -6 dB SACD
        // headroom scaling, standard in DSD->PCM converters to match 0 dBFS PCM).
        let mut taps = [0.0f64; FIR_TAPS];
        let fc = 0.45 / DECIMATION as f64; // cutoff just below PCM Nyquist
        let mid = (FIR_TAPS - 1) as f64 * 0.5;
        let mut sum = 0.0;
        for (i, slot) in taps.iter_mut().enumerate() {
            let x = i as f64 - mid;
            let sinc = if x.abs() < 1e-12 {
                2.0 * fc
            } else {
                (2.0 * std::f64::consts::PI * fc * x).sin() / (std::f64::consts::PI * x)
            };
            let n = i as f64 / (FIR_TAPS - 1) as f64;
            let window = 0.42 - 0.5 * (2.0 * std::f64::consts::PI * n).cos()
                + 0.08 * (4.0 * std::f64::consts::PI * n).cos();
            *slot = sinc * window;
            sum += *slot;
        }
        // Normalize to 1.0 (note: SACD 0 dB is 50% modulation; full-scale PDM = +/-1.0)
        for slot in &mut taps {
            *slot /= sum;
        }

        let mut msb = [[0.0f32; 256]; FIR_BYTES];
        let mut lsb = [[0.0f32; 256]; FIR_BYTES];
        for byte_idx in 0..FIR_BYTES {
            for val in 0..256usize {
                let mut acc_msb = 0.0;
                let mut acc_lsb = 0.0;
                for bit in 0..8 {
                    let t = taps[byte_idx * 8 + bit];
                    let bit_msb = (val >> (7 - bit)) & 1;
                    let bit_lsb = (val >> bit) & 1;
                    acc_msb += if bit_msb == 1 { t } else { -t };
                    acc_lsb += if bit_lsb == 1 { t } else { -t };
                }
                msb[byte_idx][val] = acc_msb as f32;
                lsb[byte_idx][val] = acc_lsb as f32;
            }
        }
        FirTables { msb, lsb }
    })
}

trait ReadSeek: Read + Seek + Send {}
impl<T: Read + Seek + Send> ReadSeek for T {}

/// Streaming DSD decoder yielding interleaved `f32` PCM frames at `dsd_sample_rate / 32`.
pub struct DsdDecoder {
    reader: Box<dyn ReadSeek>,
    pub info: DsdInfo,
    /// Current PCM output frame position (`0..info.pcm_frames()`).
    pcm_frame_pos: u64,
    /// Per-channel sliding window of the last `FIR_BYTES` DSD bytes (newest at end).
    history: Vec<[u8; FIR_BYTES]>,
    /// Reusable block read buffer for DSF / DFF reads.
    raw_buf: Vec<u8>,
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
        let history = vec![[0x69u8; FIR_BYTES]; info.channels]; // 0x69 = DSD silence pattern
        Ok(Self {
            reader,
            info,
            pcm_frame_pos: 0,
            history,
            raw_buf: Vec::new(),
        })
    }

    pub fn position_seconds(&self) -> f64 {
        self.pcm_frame_pos as f64 / self.info.pcm_sample_rate as f64
    }

    pub fn seek(&mut self, seconds: f64) -> Result<f64> {
        let clamped = if seconds.is_finite() {
            seconds.clamp(0.0, self.info.duration)
        } else {
            0.0
        };
        let target_frame = (clamped * self.info.pcm_sample_rate as f64).round() as u64;
        self.pcm_frame_pos = target_frame.min(self.info.pcm_frames());
        self.history.fill([0x69u8; FIR_BYTES]);
        Ok(self.position_seconds())
    }

    /// Decodes up to 1024 PCM frames into `out` (interleaved `f32`), returning frame count or `None` at EOF.
    pub fn next_chunk(&mut self, out: &mut Vec<f32>) -> Result<Option<usize>> {
        let total_pcm = self.info.pcm_frames();
        if self.pcm_frame_pos >= total_pcm {
            return Ok(None);
        }
        let frames_to_decode = (total_pcm - self.pcm_frame_pos).min(1024) as usize;
        let channels = self.info.channels;
        // 32 DSD bits = 4 DSD bytes per channel per PCM frame.
        const BYTES_PER_PCM_FRAME: usize = DECIMATION / 8;

        let tables = fir_tables();
        let lut = if self.info.lsb_first {
            &tables.lsb
        } else {
            &tables.msb
        };

        out.clear();
        out.reserve(frames_to_decode * channels);

        let dsd_byte_start = self.pcm_frame_pos * BYTES_PER_PCM_FRAME as u64;
        let dsd_bytes_needed = frames_to_decode * BYTES_PER_PCM_FRAME;

        match self.info.format {
            DsdFormat::Dff => {
                // Byte-interleaved per sample byte: [ch0_b0, ch1_b0, ch0_b1, ch1_b1, ...]
                let file_offset = self.info.data_offset + dsd_byte_start * channels as u64;
                let total_read_bytes = dsd_bytes_needed * channels;
                self.raw_buf.resize(total_read_bytes, 0x69);
                self.reader.seek(SeekFrom::Start(file_offset))?;
                let read = read_as_much_as_possible(&mut *self.reader, &mut self.raw_buf)?;
                if read == 0 {
                    self.pcm_frame_pos = total_pcm;
                    return Ok(None);
                }
                if read < total_read_bytes {
                    self.raw_buf[read..].fill(0x69);
                }
                for frame_idx in 0..frames_to_decode {
                    for ch in 0..channels {
                        let hist = &mut self.history[ch];
                        // Shift previous 4 bytes left and append 4 new DSD bytes for this channel.
                        hist.copy_within(BYTES_PER_PCM_FRAME..FIR_BYTES, 0);
                        for b in 0..BYTES_PER_PCM_FRAME {
                            let sample_byte_idx = frame_idx * BYTES_PER_PCM_FRAME + b;
                            hist[FIR_BYTES - BYTES_PER_PCM_FRAME + b] =
                                self.raw_buf[sample_byte_idx * channels + ch];
                        }
                        let mut sample = 0.0f32;
                        for (tap_byte, &byte_val) in hist.iter().enumerate() {
                            sample += lut[tap_byte][byte_val as usize];
                        }
                        out.push(sample.clamp(-1.0, 1.0));
                    }
                }
            }
            DsdFormat::Dsf => {
                // Block-interleaved: each block has `block_size` bytes for ch0, then ch1, ...
                let blk = self.info.block_size_per_channel as u64;
                let first_block = dsd_byte_start / blk;
                let last_block = (dsd_byte_start + dsd_bytes_needed as u64 - 1) / blk;
                let block_stride = blk * channels as u64;
                let blocks_to_read = (last_block - first_block + 1) as usize;
                let total_bytes = blocks_to_read * block_stride as usize;
                self.raw_buf.resize(total_bytes, 0x69);
                self.reader
                    .seek(SeekFrom::Start(self.info.data_offset + first_block * block_stride))?;
                let read = read_as_much_as_possible(&mut *self.reader, &mut self.raw_buf)?;
                if read == 0 {
                    self.pcm_frame_pos = total_pcm;
                    return Ok(None);
                }
                if read < total_bytes {
                    self.raw_buf[read..].fill(0x69);
                }
                for frame_idx in 0..frames_to_decode {
                    let byte_base = dsd_byte_start + (frame_idx * BYTES_PER_PCM_FRAME) as u64;
                    for ch in 0..channels {
                        let hist = &mut self.history[ch];
                        hist.copy_within(BYTES_PER_PCM_FRAME..FIR_BYTES, 0);
                        for b in 0..BYTES_PER_PCM_FRAME {
                            let abs_ch_byte = byte_base + b as u64;
                            let block_idx = (abs_ch_byte / blk - first_block) as usize;
                            let in_block = (abs_ch_byte % blk) as usize;
                            let raw_pos =
                                block_idx * block_stride as usize + ch * blk as usize + in_block;
                            hist[FIR_BYTES - BYTES_PER_PCM_FRAME + b] =
                                self.raw_buf.get(raw_pos).copied().unwrap_or(0x69);
                        }
                        let mut sample = 0.0f32;
                        for (tap_byte, &byte_val) in hist.iter().enumerate() {
                            sample += lut[tap_byte][byte_val as usize];
                        }
                        out.push(sample.clamp(-1.0, 1.0));
                    }
                }
            }
        }

        self.pcm_frame_pos += frames_to_decode as u64;
        Ok(Some(frames_to_decode))
    }
}

fn read_as_much_as_possible<R: Read + ?Sized>(r: &mut R, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        match r.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(total)
}

/// Packs two 8-bit DSD bytes (`msb_byte`, `lsb_byte`) into a 24-bit DoP v1.1 (DSD over PCM)
/// sample stored in the upper 24 bits of a `u32` (`[marker, msb, lsb, 0x00]`), alternating
/// `0x05` / `0xFA` markers across consecutive frames.
pub fn pack_dop_frame(msb_byte: u8, lsb_byte: u8, alternate: bool) -> u32 {
    let marker: u32 = if alternate { 0xFA } else { 0x05 };
    (marker << 24) | ((msb_byte as u32) << 16) | ((lsb_byte as u32) << 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_synthetic_dsf(dsd_rate: u32, fill_byte: u8, num_blocks: usize) -> Vec<u8> {
        let block_size: usize = 64;
        let channels: usize = 2;
        let data_bytes = num_blocks * block_size * channels;
        let total_dsd_samples = (num_blocks * block_size * 8) as u64;
        let total_file_size = 28 + 52 + 12 + data_bytes as u64;
        let mut out = Vec::with_capacity(total_file_size as usize);
        // DSD chunk (28 bytes)
        out.extend_from_slice(b"DSD ");
        out.extend_from_slice(&28u64.to_le_bytes());
        out.extend_from_slice(&total_file_size.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes()); // no ID3
        // fmt chunk (52 bytes)
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&52u64.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes()); // version
        out.extend_from_slice(&0u32.to_le_bytes()); // format id = DSD raw
        out.extend_from_slice(&2u32.to_le_bytes()); // stereo
        out.extend_from_slice(&(channels as u32).to_le_bytes());
        out.extend_from_slice(&dsd_rate.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes()); // LSB first
        out.extend_from_slice(&total_dsd_samples.to_le_bytes());
        out.extend_from_slice(&(block_size as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // reserved
        // data chunk
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(12 + data_bytes as u64).to_le_bytes());
        out.resize(out.len() + data_bytes, fill_byte);
        out
    }

    fn build_synthetic_dff(dsd_rate: u32, fill_byte: u8, bytes_per_channel: usize) -> Vec<u8> {
        let channels: u16 = 2;
        let data_bytes = bytes_per_channel * channels as usize;
        // Subchunks inside PROP: "SND " (4) + FS (16) + CHNL (14+8=22) + CMPR (16)
        let mut prop = Vec::new();
        prop.extend_from_slice(b"SND ");
        prop.extend_from_slice(b"FS  ");
        prop.extend_from_slice(&4u64.to_be_bytes());
        prop.extend_from_slice(&dsd_rate.to_be_bytes());
        prop.extend_from_slice(b"CHNL");
        prop.extend_from_slice(&10u64.to_be_bytes());
        prop.extend_from_slice(&channels.to_be_bytes());
        prop.extend_from_slice(b"SLFTSRGT");
        prop.extend_from_slice(b"CMPR");
        prop.extend_from_slice(&4u64.to_be_bytes());
        prop.extend_from_slice(b"DSD ");

        let frm8_payload_size = 4 + 12 + prop.len() as u64 + 12 + data_bytes as u64;
        let mut out = Vec::new();
        out.extend_from_slice(b"FRM8");
        out.extend_from_slice(&frm8_payload_size.to_be_bytes());
        out.extend_from_slice(b"DSD ");
        out.extend_from_slice(b"PROP");
        out.extend_from_slice(&(prop.len() as u64).to_be_bytes());
        out.extend_from_slice(&prop);
        out.extend_from_slice(b"DSD ");
        out.extend_from_slice(&(data_bytes as u64).to_be_bytes());
        out.resize(out.len() + data_bytes, fill_byte);
        out
    }

    #[test]
    fn decodes_and_seeks_synthetic_dsf_silence_and_dc() {
        // 0x69 (01101001) has equal 1s and 0s -> ~0.0 silence
        let dsf_silence = build_synthetic_dsf(2_822_400, 0x69, 4);
        let mut dec = DsdDecoder::open_bytes(dsf_silence).unwrap();
        assert_eq!(dec.info.rate_label(), "DSD64");
        assert_eq!(dec.info.pcm_sample_rate, 88_200);
        assert_eq!(dec.info.channels, 2);
        let mut out = Vec::new();
        let frames = dec.next_chunk(&mut out).unwrap().unwrap();
        assert_eq!(frames, 64); // 4 blocks * 64 bytes / 4 bytes_per_pcm_frame
        let max_abs = out.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(max_abs < 0.05, "DSD silence should be near zero, got {max_abs}");

        // 0xFF (all 1s) -> approaches +1.0 after FIR fills
        let dsf_dc = build_synthetic_dsf(2_822_400, 0xFF, 4);
        let mut dec_dc = DsdDecoder::open_bytes(dsf_dc).unwrap();
        dec_dc.next_chunk(&mut out).unwrap().unwrap();
        assert!((*out.last().unwrap() - 1.0).abs() < 1e-3);

        // Seek back to start
        let pos = dec_dc.seek(0.0).unwrap();
        assert_eq!(pos, 0.0);
    }

    #[test]
    fn decodes_synthetic_dff_dsd128() {
        let dff = build_synthetic_dff(5_644_800, 0x69, 256);
        let mut dec = DsdDecoder::open_bytes(dff).unwrap();
        assert_eq!(dec.info.rate_label(), "DSD128");
        assert_eq!(dec.info.pcm_sample_rate, 176_400);
        let mut out = Vec::new();
        let frames = dec.next_chunk(&mut out).unwrap().unwrap();
        assert_eq!(frames, 64);
    }

    #[test]
    fn dop_v11_alternates_0x05_and_0xfa_markers() {
        assert_eq!(pack_dop_frame(0xAB, 0xCD, false), 0x05AB_CD00);
        assert_eq!(pack_dop_frame(0x12, 0x34, true), 0xFA12_3400);
    }
}
