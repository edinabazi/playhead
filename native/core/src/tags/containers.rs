//! Finds the tags inside each container the library accepts and hands them to the collector in
//! file order, as music-metadata's parsers did.

use std::io::{Read, Seek, SeekFrom};

use super::collector::{Collector, TagType, Value};
use super::id3::{
    find_ape, io, read_ape, read_at, read_fully, read_id3v1, read_id3v2, read_leading_id3v2,
};
use super::text::{
    decode_ascii, decode_base64, decode_latin1, decode_utf8, decode_windows1252, genre_name,
    js_trim,
};
use super::TagReadError;

/// MPEG and ADTS files: ID3v2 tags at the start, then an APEv2 and an ID3v1 tag at the end.
pub fn read_mpeg<R: Read + Seek>(
    reader: &mut R,
    file_size: u64,
    include_picture: bool,
    collector: &mut Collector,
) -> Result<(), TagReadError> {
    reader.seek(SeekFrom::Start(0)).map_err(io)?;
    if !read_leading_id3v2(reader, file_size, include_picture, collector)? {
        return Ok(());
    }
    read_trailing_tags(reader, file_size, include_picture, collector)
}

fn read_trailing_tags<R: Read + Seek>(
    reader: &mut R,
    file_size: u64,
    include_picture: bool,
    collector: &mut Collector,
) -> Result<(), TagReadError> {
    if let Some(location) = find_ape(reader, file_size)? {
        read_ape(reader, file_size, &location, include_picture, collector)?;
    }
    if file_size >= 128 {
        if let Some(tag) = read_at(reader, file_size - 128, 128)? {
            read_id3v1(&tag, collector);
        }
    }
    Ok(())
}

/// What music-metadata took from a FLAC file's own structure for its duration and bitrate.
#[derive(Debug, Default)]
pub struct FlacStream {
    pub sample_rate: u32,
    pub channels: u8,
    pub bits_per_sample: u8,
    pub total_samples: u64,
    /// Where the audio frames start, `None` if the file ended inside a metadata block it read.
    pub audio_start: Option<u64>,
}

/// FLAC: optional ID3v2 tags, the metadata blocks, then APEv2 and ID3v1 at the end.
pub fn read_flac<R: Read + Seek>(
    reader: &mut R,
    file_size: u64,
    include_picture: bool,
    collector: &mut Collector,
) -> Result<FlacStream, TagReadError> {
    let mut stream = FlacStream::default();
    reader.seek(SeekFrom::Start(0)).map_err(io)?;
    if !read_leading_id3v2(reader, file_size, include_picture, collector)? {
        return Ok(stream);
    }
    let mut marker = [0u8; 4];
    if !read_fully(reader, &mut marker)? {
        return Ok(stream);
    }
    if &marker != b"fLaC" {
        return Err(TagReadError::Format("Invalid FLAC preamble".into()));
    }
    // Skipping past the end stops at the end, as music-metadata's tokenizer did; reading a block
    // the file cuts short ends the parse.
    let mut position = reader.stream_position().map_err(io)?;
    loop {
        let Some(header) = read_at(reader, position, 4)? else {
            return Ok(stream);
        };
        position += 4;
        let last = header[0] & 0x80 != 0;
        let block_type = header[0] & 0x7f;
        let length = u32::from_be_bytes([0, header[1], header[2], header[3]]) as usize;
        let read_block = match block_type {
            0 | 4 => true,
            6 => include_picture,
            _ => false,
        };
        if read_block {
            let Some(block) = read_at(reader, position, length)? else {
                return Ok(stream);
            };
            match block_type {
                0 if block.len() >= 18 => {
                    stream.sample_rate = (u32::from(block[10]) << 12)
                        | (u32::from(block[11]) << 4)
                        | (u32::from(block[12]) >> 4);
                    stream.channels = ((block[12] >> 1) & 0x07) + 1;
                    stream.bits_per_sample = (((block[12] & 0x01) << 4) | (block[13] >> 4)) + 1;
                    stream.total_samples = (u64::from(block[13] & 0x0f) << 32)
                        | u64::from(u32::from_be_bytes([
                            block[14], block[15], block[16], block[17],
                        ]));
                }
                4 => read_vorbis_comments(&block, include_picture, collector),
                6 => {
                    if let Some(picture) = vorbis_picture(&block) {
                        collector.add(TagType::Vorbis, "METADATA_BLOCK_PICTURE", picture);
                    }
                }
                _ => {}
            }
        }
        position = (position + length as u64).min(file_size);
        if last {
            break;
        }
    }
    stream.audio_start = Some(position);
    read_trailing_tags(reader, file_size, include_picture, collector)?;
    Ok(stream)
}

/// Counts ADTS frames the way music-metadata's MPEG parser did for ".aac" files: every frame
/// holds 1024 samples. Returns the sample rate, the frame count and the bytes in frames.
pub fn adts_frames<R: Read + Seek>(
    reader: &mut R,
    file_size: u64,
) -> Result<Option<(u32, u64, u64)>, TagReadError> {
    const RATES: [u32; 13] = [
        96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350,
    ];
    reader.seek(SeekFrom::Start(0)).map_err(io)?;
    let mut start = 0u64;
    // Skip ID3v2 tags.
    while let Some(header) = read_at(reader, start, 10)? {
        if &header[..3] != b"ID3" {
            break;
        }
        start += 10
            + u64::from(
                (u32::from(header[9]) & 0x7f)
                    | (u32::from(header[8]) << 7)
                    | (u32::from(header[7]) << 14)
                    | (u32::from(header[6]) << 21),
            );
    }
    let mut data = Vec::new();
    reader.seek(SeekFrom::Start(start)).map_err(io)?;
    reader
        .take(file_size.saturating_sub(start))
        .read_to_end(&mut data)
        .map_err(io)?;
    let Some(first) = data
        .windows(2)
        .position(|pair| pair[0] == 0xff && pair[1] & 0xf6 == 0xf0)
    else {
        return Ok(None);
    };
    let mut offset = first;
    let mut sample_rate = 0;
    let mut frames = 0u64;
    let mut bytes = 0u64;
    while offset + 7 <= data.len() {
        let header = &data[offset..offset + 7];
        if header[0] != 0xff || header[1] & 0xf6 != 0xf0 {
            // Lost sync: look for the next frame header.
            match data[offset + 1..]
                .windows(2)
                .position(|pair| pair[0] == 0xff && pair[1] & 0xf6 == 0xf0)
            {
                Some(next) => {
                    offset += 1 + next;
                    continue;
                }
                None => break,
            }
        }
        let rate_index = usize::from((header[2] >> 2) & 0x0f);
        if frames == 0 {
            sample_rate = RATES.get(rate_index).copied().unwrap_or(0);
        }
        let length = (usize::from(header[3] & 0x03) << 11)
            | (usize::from(header[4]) << 3)
            | usize::from(header[5] >> 5);
        frames += 1;
        bytes += length as u64;
        offset += length.max(7);
    }
    Ok((sample_rate > 0 && frames > 0).then_some((sample_rate, frames, bytes)))
}

/// Where music-metadata's Opus bitrate starts counting: the end of the first audio page minus the
/// length of the comment packet that precedes it.
pub fn opus_data_offset<R: Read + Seek>(reader: &mut R) -> Result<Option<u64>, TagReadError> {
    let mut position = 0u64;
    let mut pending = 0u64;
    let mut page = 0;
    loop {
        let Some(header) = read_at(reader, position, 27)? else {
            return Ok(None);
        };
        if &header[..4] != b"OggS" {
            return Ok(None);
        }
        let flags = header[5];
        let segments = usize::from(header[26]);
        let Some(table) = read_at(reader, position + 27, segments)? else {
            return Ok(None);
        };
        let payload: u64 = table.iter().map(|size| u64::from(*size)).sum();
        position += 27 + segments as u64 + payload;
        page += 1;
        if page == 1 {
            continue;
        }
        let continued = flags & 0x01 != 0;
        if continued {
            pending += payload;
        } else if pending > 0 {
            return Ok(Some(position - pending));
        } else {
            pending = payload;
        }
        if page > 1000 {
            return Ok(None);
        }
    }
}

fn read_u32_le(data: &[u8], offset: usize) -> Option<u32> {
    data.get(offset..offset + 4)
        .map(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn read_u32_be(data: &[u8], offset: usize) -> Option<u32> {
    data.get(offset..offset + 4)
        .map(|bytes| u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// A Vorbis comment block: a vendor string, then "KEY=value" comments.
fn read_vorbis_comments(block: &[u8], include_picture: bool, collector: &mut Collector) {
    let Some(vendor_length) = read_u32_le(block, 0) else {
        return;
    };
    let mut offset = 4 + vendor_length as usize;
    let Some(count) = read_u32_le(block, offset) else {
        return;
    };
    offset += 4;
    for _ in 0..count {
        let Some(length) = read_u32_le(block, offset) else {
            return;
        };
        offset += 4;
        let end = offset.saturating_add(length as usize).min(block.len());
        let comment = decode_utf8(&block[offset.min(end)..end]);
        offset = offset.saturating_add(length as usize);
        add_vorbis_comment(&comment, include_picture, collector);
    }
}

pub fn add_vorbis_comment(comment: &str, include_picture: bool, collector: &mut Collector) {
    let (key, value) = match comment.find('=') {
        Some(index) => (&comment[..index], &comment[index + 1..]),
        None => ("", comment),
    };
    let key = key.to_uppercase();
    if key == "METADATA_BLOCK_PICTURE" {
        if !include_picture {
            return;
        }
        if let Some(picture) = decode_base64(value).and_then(|bytes| vorbis_picture(&bytes)) {
            collector.add(TagType::Vorbis, &key, picture);
        }
        return;
    }
    collector.add(TagType::Vorbis, &key, Value::Text(value.to_string()));
}

/// The FLAC picture structure, also used base64-encoded in Vorbis comments.
pub fn vorbis_picture(data: &[u8]) -> Option<Value> {
    let mime_length = read_u32_be(data, 4)? as usize;
    let format = decode_utf8(data.get(8..8 + mime_length)?);
    let mut offset = 8 + mime_length;
    let description_length = read_u32_be(data, offset)? as usize;
    offset += 4 + description_length + 16;
    let data_length = read_u32_be(data, offset)? as usize;
    offset += 4;
    let end = offset.saturating_add(data_length).min(data.len());
    let bytes = data.get(offset.min(end)..end)?.to_vec();
    Some(Value::Picture {
        format,
        data: bytes,
    })
}

/// RIFF WAVE: ID3v2 in an "id3 " chunk and RIFF INFO tags in a LIST chunk.
pub fn read_wave<R: Read + Seek>(
    reader: &mut R,
    file_size: u64,
    include_picture: bool,
    collector: &mut Collector,
) -> Result<(), TagReadError> {
    reader.seek(SeekFrom::Start(0)).map_err(io)?;
    let mut header = [0u8; 12];
    if !read_fully(reader, &mut header)? || &header[..4] != b"RIFF" {
        return Ok(());
    }
    if &header[8..12] != b"WAVE" {
        return Err(TagReadError::Format("Unsupported RIFF format".into()));
    }
    let riff_size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
    let mut remaining = i64::from(riff_size) - 4;
    // INFO tags wait for a CSET chunk naming their code page; without one they are Latin-1.
    let mut code_page: Option<u16> = None;
    let mut pending: Vec<(String, Vec<u8>)> = Vec::new();

    let result = (|| -> Result<(), TagReadError> {
        while remaining >= 8 {
            let mut chunk = [0u8; 8];
            if !read_fully(reader, &mut chunk)? {
                return Ok(());
            }
            let id = decode_latin1(&chunk[..4]);
            let size = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            remaining -= 8 + i64::from(size);
            let start = reader.stream_position().map_err(io)?;
            match id.as_str() {
                "CSET" => {
                    if size < 8 {
                        return Err(TagReadError::Format(
                            "CSET chunk must contain at least 8 bytes".into(),
                        ));
                    }
                    let Some(cset) = read_at(reader, start, size as usize)? else {
                        return Ok(());
                    };
                    code_page = Some(u16::from_le_bytes([cset[0], cset[1]]));
                    for (id, bytes) in pending.drain(..) {
                        add_info_tag(&id, &bytes, code_page, collector);
                    }
                }
                "LIST" => {
                    let Some(list_type) = read_at(reader, start, 4)? else {
                        return Ok(());
                    };
                    if &list_type == b"INFO" {
                        let mut list_remaining = i64::from(size) - 4;
                        let mut position = start + 4;
                        while list_remaining >= 8 {
                            let Some(sub) = read_at(reader, position, 8)? else {
                                return Ok(());
                            };
                            let sub_id = decode_latin1(&sub[..4]);
                            let sub_size =
                                u32::from_le_bytes([sub[4], sub[5], sub[6], sub[7]]) as usize;
                            let padded = sub_size + (sub_size & 1);
                            let Some(bytes) = read_at(reader, position + 8, padded)? else {
                                return Ok(());
                            };
                            let value = bytes[..sub_size].to_vec();
                            if code_page.is_none() {
                                collector.register(TagType::Exif);
                                pending.push((sub_id, value));
                            } else {
                                add_info_tag(&sub_id, &value, code_page, collector);
                            }
                            position += 8 + padded as u64;
                            list_remaining -= 8 + padded as i64;
                        }
                        if list_remaining != 0 {
                            return Err(TagReadError::Format(format!(
                                "Illegal remaining size: {list_remaining}"
                            )));
                        }
                    }
                }
                "id3 " | "ID3 " => {
                    let Some(chunk) = read_at(reader, start, size as usize)? else {
                        return Ok(());
                    };
                    let end = chunk.len() as u64;
                    read_id3v2(
                        &mut std::io::Cursor::new(chunk),
                        end,
                        include_picture,
                        collector,
                    )?;
                }
                _ => {}
            }
            let next = start + u64::from(size) + u64::from(size & 1);
            if next > file_size {
                return Ok(());
            }
            reader.seek(SeekFrom::Start(next)).map_err(io)?;
        }
        Ok(())
    })();
    result?;
    for (id, bytes) in pending.drain(..) {
        add_info_tag(&id, &bytes, code_page, collector);
    }
    Ok(())
}

fn add_info_tag(id: &str, bytes: &[u8], code_page: Option<u16>, collector: &mut Collector) {
    let text = match code_page {
        None | Some(0) | Some(28591) => decode_latin1(bytes),
        Some(1252) => decode_windows1252(bytes),
        Some(65001) => decode_utf8(bytes),
        Some(_) => return,
    };
    let value = text.split('\0').next().unwrap_or("").to_string();
    collector.add(TagType::Exif, id, Value::Text(value));
}

/// AIFF and AIFF-C: an "ID3 " chunk and the NAME, AUTH, "(c) " and ANNO text chunks.
pub fn read_aiff<R: Read + Seek>(
    reader: &mut R,
    file_size: u64,
    include_picture: bool,
    collector: &mut Collector,
) -> Result<(), TagReadError> {
    reader.seek(SeekFrom::Start(0)).map_err(io)?;
    let mut header = [0u8; 12];
    if !read_fully(reader, &mut header)? {
        return Err(TagReadError::Format("Invalid AIFF header".into()));
    }
    if &header[..4] != b"FORM" {
        return Err(TagReadError::Format(
            "Invalid Chunk-ID, expected 'FORM'".into(),
        ));
    }
    if &header[8..12] != b"AIFF" && &header[8..12] != b"AIFC" {
        return Err(TagReadError::Format("Unsupported AIFF type".into()));
    }
    let mut position = 12u64;
    while file_size.saturating_sub(position) >= 8 {
        let Some(chunk) = read_at(reader, position, 8)? else {
            break;
        };
        let id = decode_latin1(&chunk[..4]);
        let size = i32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        position += 8;
        let size_bytes = size.max(0) as u64;
        match id.as_str() {
            "ID3 " => {
                let Some(data) = read_at(reader, position, size_bytes as usize)? else {
                    break;
                };
                let end = data.len() as u64;
                read_id3v2(
                    &mut std::io::Cursor::new(data),
                    end,
                    include_picture,
                    collector,
                )?;
            }
            "NAME" | "AUTH" | "(c) " | "ANNO" => {
                let Some(data) = read_at(reader, position, size_bytes as usize)? else {
                    break;
                };
                for value in decode_ascii(&data).split('\0') {
                    let value = js_trim(value);
                    if !value.is_empty() {
                        collector.add(TagType::Aiff, &id, Value::Text(value.to_string()));
                    }
                }
            }
            _ => {}
        }
        // Chunks are padded to an even length.
        let next = 2 * ((f64::from(size) / 2.0).round() as i64);
        position = (position as i64 + next.max(0)) as u64;
    }
    Ok(())
}

/// MP4: the `ilst` items inside `moov/udta/meta`.
pub fn read_mp4<R: Read + Seek>(
    reader: &mut R,
    file_size: u64,
    include_picture: bool,
    collector: &mut Collector,
) -> Result<(), TagReadError> {
    walk_atoms(reader, 0, file_size, 0, include_picture, collector)
}

fn walk_atoms<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
    depth: u32,
    include_picture: bool,
    collector: &mut Collector,
) -> Result<(), TagReadError> {
    let mut position = start;
    while position + 8 <= end && depth < 8 {
        let Some(header) = read_at(reader, position, 8)? else {
            break;
        };
        let mut length = u64::from(u32::from_be_bytes([
            header[0], header[1], header[2], header[3],
        ]));
        let name = decode_latin1(&header[4..8]);
        let mut header_length = 8;
        if length == 1 {
            let Some(extended) = read_at(reader, position + 8, 8)? else {
                break;
            };
            length = u64::from_be_bytes(extended.try_into().unwrap_or([0; 8]));
            header_length = 16;
        } else if length == 0 {
            length = end - position;
        }
        if length < header_length {
            break;
        }
        let payload_start = position + header_length;
        let payload_end = (position + length).min(end);
        match name.as_str() {
            "moov" | "udta" => walk_atoms(
                reader,
                payload_start,
                payload_end,
                depth + 1,
                include_picture,
                collector,
            )?,
            "meta" => {
                // QuickTime's meta has no version bytes before its children; ISO's has four.
                let padding = match read_at(reader, payload_start + 4, 4)? {
                    Some(name) if name == b"hdlr" => 0,
                    _ => 4,
                };
                walk_atoms(
                    reader,
                    payload_start + padding,
                    payload_end,
                    depth + 1,
                    include_picture,
                    collector,
                )?;
            }
            "ilst" => {
                let Some(items) = read_at(
                    reader,
                    payload_start,
                    (payload_end - payload_start) as usize,
                )?
                else {
                    break;
                };
                read_ilst(&items, include_picture, collector);
            }
            _ => {}
        }
        position += length;
    }
    Ok(())
}

fn read_ilst(items: &[u8], include_picture: bool, collector: &mut Collector) {
    let mut offset = 0;
    while offset + 8 <= items.len() {
        let length = read_u32_be(items, offset).unwrap_or(0) as usize;
        if length < 8 {
            break;
        }
        let end = (offset + length).min(items.len());
        let mut key = decode_latin1(&items[offset + 4..offset + 8]);
        let mut child = offset + 8;
        while child + 8 <= end {
            let child_length = read_u32_be(items, child).unwrap_or(0) as usize;
            if child_length < 8 {
                break;
            }
            let child_end = (child + child_length).min(end);
            let payload = &items[child + 8..child_end];
            match &items[child + 4..child + 8] {
                b"data" => add_mp4_value(&key, payload, include_picture, collector),
                b"name" | b"mean" => {
                    key.push(':');
                    key.push_str(&decode_utf8(payload.get(4..).unwrap_or(&[])));
                }
                _ => {}
            }
            child += child_length;
        }
        offset += length;
    }
}

fn add_mp4_value(key: &str, payload: &[u8], include_picture: bool, collector: &mut Collector) {
    if payload.len() < 8 || payload[0] != 0 {
        return;
    }
    let data_type = u32::from_be_bytes([0, payload[1], payload[2], payload[3]]);
    let value = &payload[8..];
    let byte = |index: usize| value.get(index).copied().unwrap_or(0);
    let tag = match data_type {
        0 => match key {
            "trkn" | "disk" => Value::Text(format!("{}/{}", byte(3), byte(5))),
            "gnre" => match genre_name(f64::from(byte(1)) - 1.0) {
                Some(genre) => Value::Text(genre.to_string()),
                None => return,
            },
            _ => return,
        },
        1 | 18 => Value::Text(decode_utf8(value)),
        13 | 14 if include_picture => Value::Picture {
            format: if data_type == 13 {
                "image/jpeg"
            } else {
                "image/png"
            }
            .to_string(),
            data: value.to_vec(),
        },
        21 | 22 => match be_integer(value, data_type == 21) {
            Some(number) => Value::Number(number),
            None => return,
        },
        65 => Value::Number(f64::from(byte(0))),
        66 => Value::Number(f64::from(u16::from_be_bytes([byte(0), byte(1)]))),
        67 => Value::Number(f64::from(u32::from_be_bytes([
            byte(0),
            byte(1),
            byte(2),
            byte(3),
        ]))),
        _ => return,
    };
    collector.add(TagType::ITunes, key, tag);
}

fn be_integer(bytes: &[u8], signed: bool) -> Option<f64> {
    let width = bytes.len();
    if !matches!(width, 1 | 2 | 3 | 4 | 8) {
        return None;
    }
    let mut unsigned: u64 = 0;
    for byte in bytes {
        unsigned = (unsigned << 8) | u64::from(*byte);
    }
    if signed && bytes[0] & 0x80 != 0 {
        let shift = 64 - 8 * width as u32;
        return Some((((unsigned << shift) as i64) >> shift) as f64);
    }
    Some(unsigned as f64)
}
