//! Pulls per-channel DSD bytes out of a DSF (block-interleaved, usually LSB-first) or DSDIFF
//! (byte-interleaved, MSB-first) data chunk, normalised to MSB-first time order: the most
//! significant bit of each returned byte is its earliest 1-bit sample.

use std::io::{Read, Seek, SeekFrom};

use super::{DsdFormat, DsdInfo};
use crate::error::Result;

/// DSD idle pattern (equal ones and zeros, no audible content). Used outside the audio data.
pub(super) const SILENCE: u8 = 0x69;

pub(super) trait ReadSeek: Read + Seek + Send {}
impl<T: Read + Seek + Send> ReadSeek for T {}

/// Reverses the bit order of every byte value (LSB-first ↔ MSB-first).
const BIT_REVERSE: [u8; 256] = {
    let mut table = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        table[i] = (i as u8).reverse_bits();
        i += 1;
    }
    table
};

#[derive(Default)]
pub(super) struct ChannelReader {
    raw: Vec<u8>,
}

impl ChannelReader {
    /// Appends bytes `start..start + count` of every channel to `bufs[channel]`, MSB-first.
    /// Positions before the start or past the end of the audio data read as `SILENCE`, so filter
    /// windows that hang over either edge stay well defined.
    pub(super) fn read(
        &mut self,
        reader: &mut dyn ReadSeek,
        info: &DsdInfo,
        start: i64,
        count: usize,
        bufs: &mut [Vec<u8>],
    ) -> Result<()> {
        let bytes_per_channel = (info.total_dsd_samples / 8) as i64;
        let end = start + count as i64;
        let lead = (-start).clamp(0, count as i64) as usize;
        let valid_start = start.max(0);
        let valid = (end.min(bytes_per_channel) - valid_start).max(0) as usize;
        let trail = count - lead - valid;
        for buf in bufs.iter_mut() {
            buf.resize(buf.len() + lead, SILENCE);
        }
        if valid > 0 {
            let (from, len) = (valid_start as u64, valid);
            let marks: Vec<usize> = bufs.iter().map(Vec::len).collect();
            match info.format {
                DsdFormat::Dff => self.read_dff(reader, info, from, len, bufs)?,
                DsdFormat::Dsf => self.read_dsf(reader, info, from, len, bufs)?,
            }
            if info.lsb_first {
                for (buf, mark) in bufs.iter_mut().zip(marks) {
                    for byte in &mut buf[mark..] {
                        *byte = BIT_REVERSE[*byte as usize];
                    }
                }
            }
        }
        for buf in bufs.iter_mut() {
            buf.resize(buf.len() + trail, SILENCE);
        }
        Ok(())
    }

    fn read_dff(
        &mut self,
        reader: &mut dyn ReadSeek,
        info: &DsdInfo,
        from: u64,
        len: usize,
        bufs: &mut [Vec<u8>],
    ) -> Result<()> {
        let channels = bufs.len();
        self.fill(
            reader,
            info.data_offset + from * channels as u64,
            len * channels,
        )?;
        for (channel, buf) in bufs.iter_mut().enumerate() {
            buf.extend(self.raw.iter().skip(channel).step_by(channels));
        }
        Ok(())
    }

    fn read_dsf(
        &mut self,
        reader: &mut dyn ReadSeek,
        info: &DsdInfo,
        from: u64,
        len: usize,
        bufs: &mut [Vec<u8>],
    ) -> Result<()> {
        let channels = bufs.len();
        let block = info.block_size_per_channel as u64;
        let stride = block * channels as u64;
        let first_block = from / block;
        let last_block = (from + len as u64 - 1) / block;
        let blocks = (last_block - first_block + 1) as usize;
        self.fill(
            reader,
            info.data_offset + first_block * stride,
            blocks * stride as usize,
        )?;
        for (channel, buf) in bufs.iter_mut().enumerate() {
            let mut pos = from;
            let end = from + len as u64;
            while pos < end {
                let in_block = pos % block;
                let run = (block - in_block).min(end - pos) as usize;
                let at = ((pos / block - first_block) * stride + channel as u64 * block + in_block)
                    as usize;
                buf.extend_from_slice(&self.raw[at..at + run]);
                pos += run as u64;
            }
        }
        Ok(())
    }

    /// Reads `len` bytes at `offset` into the scratch buffer. A short read (truncated file) leaves
    /// the rest of the buffer as silence.
    fn fill(&mut self, reader: &mut dyn ReadSeek, offset: u64, len: usize) -> Result<()> {
        self.raw.clear();
        self.raw.resize(len, SILENCE);
        reader.seek(SeekFrom::Start(offset))?;
        let mut total = 0;
        while total < len {
            match reader.read(&mut self.raw[total..]) {
                Ok(0) => break,
                Ok(n) => total += n,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }
}
