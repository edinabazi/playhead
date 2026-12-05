//! DSF (Sony DSD Stream File) and DSDIFF (Philips `.dff`) header parsing.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::{pcm_rate_for, DsdFormat, DsdInfo};
use crate::error::{CoreError, Result};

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
        return Err(CoreError::Unsupported(
            "Invalid DSF audio parameters".into(),
        ));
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
    let pcm_sample_rate = pcm_rate_for(dsd_sample_rate);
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
        return Err(CoreError::Unsupported(
            "Missing DSDIFF audio data chunk".into(),
        ));
    };
    if channels == 0 || dsd_sample_rate < 2_000_000 {
        return Err(CoreError::Unsupported("Invalid DSDIFF parameters".into()));
    }
    let bytes_per_channel = data_size / channels as u64;
    let total_dsd_samples = bytes_per_channel * 8;
    let pcm_sample_rate = pcm_rate_for(dsd_sample_rate);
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
