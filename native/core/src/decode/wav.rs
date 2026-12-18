//! Transcoding to 16-bit WAV for receivers that can't demux the source format.

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

use super::AudioFile;
use crate::dsp::TpdfDither;
use crate::error::{CoreError, Result};

/// Decodes any supported audio file (including Ogg Vorbis / Opus) to a 16-bit PCM WAV file at
/// `dest`, with TPDF dither, so receivers like macOS `AVPlayer` (AirPlay 2) can play formats they
/// don't natively demux. Mono stays mono; anything wider is reduced to its first two channels.
pub fn transcode_to_wav(source: &Path, dest: &Path) -> Result<()> {
    let mut audio = AudioFile::open(source)?;
    let channels = audio.channels.clamp(1, 2) as u16;
    let sample_rate = audio.sample_rate.max(1);
    let bits_per_sample: u16 = 16;
    let block_align = channels * (bits_per_sample / 8);
    let byte_rate = sample_rate * u32::from(block_align);

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(dest)?;
    let mut out = BufWriter::with_capacity(64 * 1024, file);
    // Reserve the 44-byte canonical RIFF/WAVE header.
    out.write_all(&[0u8; 44])?;

    let mut dither = TpdfDither::default();
    let mut buf = Vec::new();
    let mut data_bytes: u64 = 0;
    let src_ch = audio.channels.max(1);
    while audio.next_chunk(&mut buf)?.is_some() {
        for frame in buf.chunks_exact(src_ch) {
            for c in 0..usize::from(channels) {
                let pcm = dither.quantize_i16(frame[c.min(src_ch - 1)]);
                out.write_all(&pcm.to_le_bytes())?;
                data_bytes += 2;
            }
        }
    }
    out.flush()?;
    let mut file = out
        .into_inner()
        .map_err(|e| CoreError::Io(e.into_error()))?;
    let data_len = data_bytes.min(u64::from(u32::MAX - 36)) as u32;
    let riff_len = data_len.saturating_add(36);
    file.seek(SeekFrom::Start(0))?;
    file.write_all(b"RIFF")?;
    file.write_all(&riff_len.to_le_bytes())?;
    file.write_all(b"WAVEfmt ")?;
    file.write_all(&16u32.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?; // PCM
    file.write_all(&channels.to_le_bytes())?;
    file.write_all(&sample_rate.to_le_bytes())?;
    file.write_all(&byte_rate.to_le_bytes())?;
    file.write_all(&block_align.to_le_bytes())?;
    file.write_all(&bits_per_sample.to_le_bytes())?;
    file.write_all(b"data")?;
    file.write_all(&data_len.to_le_bytes())?;
    file.flush()?;
    Ok(())
}
