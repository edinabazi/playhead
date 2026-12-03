//! ID3v2, ID3v1 and APEv2 tags, read the way music-metadata reads them. It keeps going past
//! frames it does not understand, which is what lets a file with one malformed frame still show
//! its genre and cover.

use std::borrow::Cow;
use std::io::{Read, Seek, SeekFrom};

use super::collector::{Collector, SyncLyricsLine, SyncLyricsTag, TagType, Value};
use super::text::{
    decode_latin1, decode_string, decode_utf8, find_zero, genre_name, js_parse_int, js_trim, tail,
    trim_null_padding, Encoding,
};
use super::TagReadError;

const HEADER_LENGTH: u64 = 10;

/// Reads the ID3v2 tag at the reader's position, which must start with "ID3". `end` is where the
/// data ends (the file or chunk size). Returns `false` when the data ended early: music-metadata
/// stopped reading the file there.
pub fn read_id3v2<R: Read + Seek>(
    reader: &mut R,
    end: u64,
    include_picture: bool,
    collector: &mut Collector,
) -> Result<bool, TagReadError> {
    let start = reader.stream_position().map_err(io)?;
    let mut header = [0u8; 10];
    if !read_fully(reader, &mut header)? {
        return Ok(false);
    }
    if &header[..3] != b"ID3" {
        return Err(TagReadError::Format(
            "expected ID3-header file-identifier 'ID3' was not found".into(),
        ));
    }
    let major = header[3];
    let flags = header[5];
    let size = u64::from(syncsafe(&header[6..10]));
    let remaining = end.saturating_sub(start + HEADER_LENGTH);
    if size > remaining {
        return Err(TagReadError::Format(format!(
            "ID3v2 tag size {size} exceeds remaining file size {remaining}"
        )));
    }

    let mut data_length = size as i64;
    if flags & 0x40 != 0 {
        let mut extended = [0u8; 10];
        if !read_fully(reader, &mut extended)? {
            return Ok(false);
        }
        let extended_size =
            u32::from_be_bytes([extended[0], extended[1], extended[2], extended[3]]);
        if extended_size > 10 {
            reader
                .seek(SeekFrom::Current(i64::from(extended_size - 10)))
                .map_err(io)?;
        }
        data_length -= i64::from(extended_size);
    }
    if data_length < 0 {
        return Err(TagReadError::Format(
            "Invalid ID3v2 extended header size".into(),
        ));
    }
    let mut data = vec![0u8; data_length as usize];
    if !read_fully(reader, &mut data)? {
        return Ok(false);
    }
    if data.is_empty() {
        return Ok(true);
    }
    let Some(tag_type) = TagType::id3v2(major) else {
        return Err(TagReadError::Format(format!(
            "Unexpected majorVer: {major}"
        )));
    };
    parse_frames(&data, major, tag_type, include_picture, collector);
    Ok(true)
}

/// Reads every ID3v2 tag at the reader's position, one after another, as music-metadata did at
/// the start of MPEG and FLAC files. Returns `false` when the data ended inside a tag.
pub fn read_leading_id3v2<R: Read + Seek>(
    reader: &mut R,
    end: u64,
    include_picture: bool,
    collector: &mut Collector,
) -> Result<bool, TagReadError> {
    loop {
        let position = reader.stream_position().map_err(io)?;
        let mut identifier = [0u8; 3];
        let found = read_fully(reader, &mut identifier)?;
        reader.seek(SeekFrom::Start(position)).map_err(io)?;
        if !found || &identifier != b"ID3" {
            return Ok(true);
        }
        if !read_id3v2(reader, end, include_picture, collector)? {
            return Ok(false);
        }
    }
}

fn syncsafe(bytes: &[u8]) -> u32 {
    (u32::from(bytes[3]) & 0x7f)
        | (u32::from(bytes[2]) << 7)
        | (u32::from(bytes[1]) << 14)
        | (u32::from(bytes[0]) << 21)
}

fn parse_frames(
    data: &[u8],
    major: u8,
    tag_type: TagType,
    include_picture: bool,
    collector: &mut Collector,
) {
    let header_length = if major == 2 { 6 } else { 10 };
    let mut offset = 0usize;
    while offset != data.len() && offset + header_length <= data.len() {
        let header = &data[offset..offset + header_length];
        offset += header_length;
        let (id, length, format_flags) = if major == 2 {
            let id: String = header[..3]
                .iter()
                .map(|byte| char::from(byte & 0x7f))
                .collect();
            let length = u32::from_be_bytes([0, header[3], header[4], header[5]]);
            (id, length, 0u8)
        } else {
            let id: String = header[..4]
                .iter()
                .map(|byte| char::from(byte & 0x7f))
                .collect();
            let length = if major == 4 {
                syncsafe(&header[4..8])
            } else {
                u32::from_be_bytes([header[4], header[5], header[6], header[7]])
            };
            (id, length, header[9])
        };
        let length = length as usize;
        let frame = &data[offset..offset.saturating_add(length).min(data.len())];
        offset = offset.saturating_add(length);

        let mut bytes = Cow::Borrowed(frame);
        // Only ID3v2.4 has per-frame unsynchronisation and data length indicators.
        if major == 4 {
            if format_flags & 0x02 != 0 {
                bytes = Cow::Owned(remove_unsync_bytes(&bytes));
            }
            if format_flags & 0x01 != 0 {
                bytes = Cow::Owned(tail(&bytes, 4).to_vec());
            }
        }
        read_frame(&id, &bytes, major, tag_type, include_picture, collector);
    }
}

pub(crate) fn remove_unsync_bytes(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i + 1 < bytes.len() {
        out.push(bytes[i]);
        i += if bytes[i] == 0xff && bytes[i + 1] == 0 {
            2
        } else {
            1
        };
    }
    if i < bytes.len() {
        out.push(bytes[i]);
    }
    out
}

fn read_frame(
    id: &str,
    data: &[u8],
    major: u8,
    tag_type: TagType,
    include_picture: bool,
    collector: &mut Collector,
) {
    if data.is_empty() {
        return;
    }
    let encoding = Encoding::from_id3(data[0]);
    let mut add = |id: &str, value: String| collector.add(tag_type, id, Value::Text(value));

    if id != "TXXX" && id.starts_with('T') {
        let Some(text) = decode_string(&data[1..], encoding) else {
            return;
        };
        let text = trim_null_padding(&text);
        match id {
            "TMCL" | "TIPL" | "PCS" | "PCST" => {}
            "TRK" | "TRCK" | "TPOS" | "TIT1" | "TIT2" | "TIT3" => add(id, text.to_string()),
            "TCOM" | "TEXT" | "TOLY" | "TOPE" | "TPE1" | "TSRC" => {
                for value in split_value(id, text, major) {
                    add(id, value);
                }
            }
            "TCO" | "TCON" => {
                for value in split_value(id, text, major) {
                    for genre in parse_genre(&value) {
                        add(id, genre);
                    }
                }
            }
            _ => {
                let values = if major >= 4 {
                    split_value(id, text, major)
                } else {
                    vec![text.to_string()]
                };
                for value in values {
                    add(id, value);
                }
            }
        }
        return;
    }

    match id {
        "TXXX" => {
            let (description, rest) = read_identifier_and_data(&data[1..], encoding);
            let Some(text) = decode_string(rest, encoding) else {
                return;
            };
            let key = if description.is_empty() {
                "TXXX".to_string()
            } else {
                format!("TXXX:{description}")
            };
            for value in split_value("TXXX", trim_null_padding(&text), major) {
                add(&key, value);
            }
        }
        "COM" | "COMM" => {
            // Encoding, a three-letter language, a description, then the text.
            let Some(rest) = data.get(4..) else {
                return;
            };
            let (description, rest) = read_identifier_and_data(rest, encoding);
            let zero = find_zero(rest, encoding);
            let Some(text) = decode_string(&rest[..zero.min(rest.len())], encoding) else {
                return;
            };
            // Only comments without a description are the user's; others hold data such as
            // iTunes' gapless and volume values, which the tag editor must not show as text.
            let plain = description
                .trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace())
                .is_empty();
            if plain {
                add(id, text);
            } else {
                add(&format!("{id}:{description}"), text);
            }
        }
        "ULT" | "USLT" => {
            // Encoding (1), language (3), null-terminated description, then lyrics text.
            let Some(rest) = data.get(4..) else {
                return;
            };
            let (_description, rest) = read_identifier_and_data(rest, encoding);
            let Some(text) = decode_string(rest, encoding) else {
                return;
            };
            let text = trim_null_padding(&text);
            if !text.is_empty() {
                add(id, text.to_string());
            }
        }
        "SLT" | "SYLT" => {
            // Encoding (1), language (3), timestamp format (1), content type (1),
            // null-terminated description, then repeating (null-terminated text, u32 BE timestamp).
            let Some(rest) = data.get(6..) else {
                return;
            };
            let time_stamp_format = data[4];
            let (_description, mut cursor) = read_identifier_and_data(rest, encoding);
            let mut lines = Vec::new();
            while !cursor.is_empty() {
                let zero = find_zero(cursor, encoding);
                let text = decode_string(&cursor[..zero.min(cursor.len())], encoding)
                    .unwrap_or_default();
                let after_null = zero + encoding.null_length();
                if after_null + 4 > cursor.len() {
                    break;
                }
                let ts_bytes = &cursor[after_null..after_null + 4];
                let timestamp =
                    u32::from_be_bytes([ts_bytes[0], ts_bytes[1], ts_bytes[2], ts_bytes[3]]);
                lines.push(SyncLyricsLine { text, timestamp });
                cursor = &cursor[after_null + 4..];
            }
            if !lines.is_empty() {
                collector.add(
                    tag_type,
                    id,
                    Value::SyncLyrics(SyncLyricsTag {
                        time_stamp_format,
                        lines,
                    }),
                );
            }
        }
        "WXXX" => {
            let (description, rest) = read_identifier_and_data(&data[1..], encoding);
            let url = decode_latin1(rest);
            let url = trim_null_padding(&url);
            if !url.is_empty() {
                let key = if description.is_empty() {
                    "WXXX".to_string()
                } else {
                    format!("WXXX:{description}")
                };
                add(&key, url.to_string());
            }
        }
        _ if id.starts_with('W') => {
            let url = decode_latin1(data);
            let url = trim_null_padding(&url);
            if !url.is_empty() {
                add(id, url.to_string());
            }
        }
        "PIC" | "APIC" if include_picture => {
            let mut rest = &data[1..];
            let format = if major == 2 {
                let format = decode_latin1(&rest[..rest.len().min(3)]);
                rest = tail(rest, 3);
                format
            } else {
                let zero = find_zero(rest, Encoding::Latin1);
                let format = decode_latin1(&rest[..zero]);
                rest = tail(rest, zero + 1);
                format
            };
            let format = match format.to_lowercase().as_str() {
                "jpg" => "image/jpeg".to_string(),
                "png" => "image/png".to_string(),
                other => other.to_string(),
            };
            rest = tail(rest, 1); // picture type
            let zero = find_zero(rest, encoding);
            rest = tail(rest, zero + encoding.null_length());
            collector.add(
                tag_type,
                id,
                Value::Picture {
                    format,
                    data: rest.to_vec(),
                },
            );
        }
        _ => {}
    }
}

fn read_identifier_and_data(data: &[u8], encoding: Encoding) -> (String, &[u8]) {
    let zero = find_zero(data, encoding);
    let identifier = decode_string(&data[..zero], encoding).unwrap_or_default();
    if zero >= data.len() {
        return (identifier, &[]);
    }
    (identifier, tail(data, zero + encoding.null_length()))
}

/// ID3v2.4 separates values with a zero byte; ID3v2.3 and 2.2 do too in practice, and some of
/// their frames use "/" instead.
fn split_value(id: &str, text: &str, major: u8) -> Vec<String> {
    const SLASH_SEPARATED: [&str; 16] = [
        "TPE1", "TPE2", "TPE3", "TPE4", "TCOM", "TEXT", "TOLY", "TOPE", "TP1", "TCM", "TXT", "TOA",
        "TOL", "TXXX", "TSRC", "IPLS",
    ];
    let mut values: Vec<&str> = text.split('\0').collect();
    if major < 4 && values.len() == 1 && SLASH_SEPARATED.contains(&id) {
        values = text.split('/').collect();
    }
    values
        .into_iter()
        .map(|value| js_trim(trim_null_padding(value)).to_string())
        .collect()
}

/// Turns "(17)Rock", "(RX)", "Dubstep" and numeric genres into names.
pub fn parse_genre(value: &str) -> Vec<String> {
    let mut genres = Vec::new();
    let mut code: Option<String> = None;
    let mut word = String::new();
    for c in value.chars() {
        if let Some(current) = code.as_mut() {
            if c == '(' && current.is_empty() {
                word.push('(');
                code = None;
            } else if c == ')' {
                if !word.is_empty() {
                    genres.push(std::mem::take(&mut word));
                }
                if let Some(genre) = genre_code(current) {
                    genres.push(genre);
                }
                code = None;
            } else {
                current.push(c);
            }
        } else if c == '(' {
            code = Some(String::new());
        } else {
            word.push(c);
        }
    }
    if !word.is_empty() {
        let word = if genres.is_empty() && word.bytes().all(|byte| byte.is_ascii_digit()) {
            genre_code(&word)
        } else {
            Some(word)
        };
        if let Some(word) = word.filter(|word| !word.is_empty()) {
            genres.push(word);
        }
    }
    genres
}

fn genre_code(code: &str) -> Option<String> {
    match code {
        "RX" => Some("Remix".into()),
        "CR" => Some("Cover".into()),
        _ if code.bytes().all(|byte| byte.is_ascii_digit()) => {
            genre_name(js_parse_int(code)).map(str::to_string)
        }
        _ => None,
    }
}

/// The 128-byte ID3v1 tag at the end of a file, if the bytes are one.
pub fn read_id3v1(tag: &[u8], collector: &mut Collector) {
    if tag.len() < 128 || &tag[..3] != b"TAG" {
        return;
    }
    let field = |start: usize, length: usize| -> Option<String> {
        let text = decode_latin1(&tag[start..start + length]);
        let text = text.split('\0').next().unwrap_or("");
        let text = js_trim(text);
        (!text.is_empty()).then(|| text.to_string())
    };
    let has_track = tag[125] == 0 && tag[126] != 0;
    let fields = [
        ("title", field(3, 30)),
        ("artist", field(33, 30)),
        ("album", field(63, 30)),
        ("comment", field(97, if has_track { 28 } else { 30 })),
    ];
    for (id, value) in fields {
        if let Some(value) = value {
            collector.add(TagType::Id3v1, id, Value::Text(value));
        }
    }
    if has_track {
        collector.add(TagType::Id3v1, "track", Value::Number(f64::from(tag[126])));
    }
    if let Some(year) = field(93, 4) {
        collector.add(TagType::Id3v1, "year", Value::Text(year));
    }
    if let Some(genre) = genre_name(f64::from(tag[127])) {
        collector.add(TagType::Id3v1, "genre", Value::Text(genre.to_string()));
    }
}

/// Where an APEv2 tag's items start, found the way music-metadata's `scanAppendingHeaders` looked
/// for it: before any ID3v1 tag and Lyrics3 block at the end of the file.
pub struct ApeLocation {
    pub items_offset: u64,
    pub size: u32,
    pub fields: u32,
}

pub fn find_ape<R: Read + Seek>(
    reader: &mut R,
    file_size: u64,
) -> Result<Option<ApeLocation>, TagReadError> {
    let mut offset = file_size as f64;
    if file_size >= 128 && read_at(reader, file_size - 128, 3)?.as_deref() == Some(&b"TAG"[..]) {
        offset -= 128.0;
        if file_size >= 143 {
            if let Some(lyrics) = read_at(reader, file_size - 143, 15)? {
                if &lyrics[6..] == b"LYRICS200" {
                    offset -= js_parse_int(&decode_latin1(&lyrics[..6])) + 15.0;
                }
            }
        }
    }
    if offset.is_nan() || offset <= 32.0 {
        return Ok(None);
    }
    let offset = offset as u64;
    let Some(footer) = read_at(reader, offset - 32, 32)? else {
        return Ok(None);
    };
    if &footer[..8] != b"APETAGEX" {
        return Ok(None);
    }
    let size = u32::from_le_bytes([footer[12], footer[13], footer[14], footer[15]]);
    let fields = u32::from_le_bytes([footer[16], footer[17], footer[18], footer[19]]);
    let flags = u32::from_le_bytes([footer[20], footer[21], footer[22], footer[23]]);
    let is_header = flags & (1 << 29) != 0;
    let items_offset = if is_header {
        offset
    } else {
        offset.saturating_sub(u64::from(size))
    };
    Ok(Some(ApeLocation {
        items_offset,
        size,
        fields,
    }))
}

pub fn read_ape<R: Read + Seek>(
    reader: &mut R,
    file_size: u64,
    location: &ApeLocation,
    include_picture: bool,
    collector: &mut Collector,
) -> Result<(), TagReadError> {
    let mut remaining = i64::from(location.size) - 32;
    let mut position = location.items_offset;
    for _ in 0..location.fields {
        if remaining < 8 {
            break;
        }
        let Some(item_header) = read_at(reader, position, 8)? else {
            break;
        };
        position += 8;
        remaining -= 8;
        let size = u32::from_le_bytes([
            item_header[0],
            item_header[1],
            item_header[2],
            item_header[3],
        ]);
        let flags = u32::from_le_bytes([
            item_header[4],
            item_header[5],
            item_header[6],
            item_header[7],
        ]);
        if i64::from(size) >= remaining {
            return Err(TagReadError::Format(format!(
                "Invalid tag item size: {size}"
            )));
        }
        let key_window = (remaining - i64::from(size)).clamp(0, 256) as usize;
        let key_bytes = read_available(reader, position, key_window)?;
        let Some(zero) = key_bytes.iter().position(|byte| *byte == 0) else {
            return Err(TagReadError::Format("Unterminated tag item key".into()));
        };
        let key: String = key_bytes[..zero]
            .iter()
            .map(|byte| char::from(byte & 0x7f))
            .collect();
        position += zero as u64 + 1;
        remaining -= zero as i64 + 1;
        if u64::from(size) > file_size.saturating_sub(position) {
            return Err(TagReadError::Format(format!(
                "Invalid tag item size: {size}"
            )));
        }
        remaining -= i64::from(size);
        match (flags >> 1) & 3 {
            0 => {
                let value = read_at(reader, position, size as usize)?.unwrap_or_default();
                for value in decode_utf8(&value).split('\0') {
                    collector.add(TagType::Ape, &key, Value::Text(value.to_string()));
                }
            }
            1 if include_picture => {
                let value = read_at(reader, position, size as usize)?.unwrap_or_default();
                let zero = find_zero(&value, Encoding::Latin1);
                collector.add(
                    TagType::Ape,
                    &key,
                    Value::Picture {
                        format: String::new(),
                        data: tail(&value, zero + 1).to_vec(),
                    },
                );
            }
            _ => {}
        }
        position += u64::from(size);
    }
    Ok(())
}

pub fn io(error: std::io::Error) -> TagReadError {
    super::io_error(&error)
}

/// Fills `buffer`; `false` if the data ends first.
pub fn read_fully<R: Read>(reader: &mut R, buffer: &mut [u8]) -> Result<bool, TagReadError> {
    match reader.read_exact(buffer) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
        Err(error) => Err(io(error)),
    }
}

/// `length` bytes at `position`, or `None` if the data ends first.
pub fn read_at<R: Read + Seek>(
    reader: &mut R,
    position: u64,
    length: usize,
) -> Result<Option<Vec<u8>>, TagReadError> {
    reader.seek(SeekFrom::Start(position)).map_err(io)?;
    let mut buffer = vec![0u8; length];
    Ok(read_fully(reader, &mut buffer)?.then_some(buffer))
}

/// Up to `length` bytes at `position`.
fn read_available<R: Read + Seek>(
    reader: &mut R,
    position: u64,
    length: usize,
) -> Result<Vec<u8>, TagReadError> {
    reader.seek(SeekFrom::Start(position)).map_err(io)?;
    let mut buffer = Vec::with_capacity(length);
    reader
        .take(length as u64)
        .read_to_end(&mut buffer)
        .map_err(io)?;
    Ok(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn frame(id: &str, body: &[u8]) -> Vec<u8> {
        let mut out = id.as_bytes().to_vec();
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(body);
        out
    }

    fn tag(major: u8, frames: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = frames.concat();
        let size = body.len() as u32;
        let mut out = vec![b'I', b'D', b'3', major, 0, 0];
        out.extend_from_slice(&[
            ((size >> 21) & 0x7f) as u8,
            ((size >> 14) & 0x7f) as u8,
            ((size >> 7) & 0x7f) as u8,
            (size & 0x7f) as u8,
        ]);
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn keeps_reading_after_a_malformed_frame() {
        let mut picture = vec![0u8];
        picture.extend_from_slice(b"image/jpeg\0\x03\0\xff\xd8\xff\xe0");
        let bytes = tag(
            3,
            &[
                frame("TPE1", b"\0One/Two"),
                frame("WCOP", b"\x03\x00garbage"),
                frame("UFID", b"\0"),
                frame("TCON", b"\0(17)Dubstep"),
                frame("APIC", &picture),
            ],
        );
        let mut collector = Collector::new();
        let end = bytes.len() as u64;
        assert!(read_id3v2(&mut Cursor::new(bytes), end, true, &mut collector).unwrap());
        let collected = collector.finish();
        assert_eq!(collected.artist.as_deref(), Some("One"));
        assert_eq!(collected.genre.as_deref(), Some("Rock, Dubstep"));
        assert_eq!(
            collected.picture.as_deref(),
            Some(&[0xff, 0xd8, 0xff, 0xe0][..])
        );
    }

    #[test]
    fn a_tag_larger_than_the_file_is_an_error() {
        let mut bytes = tag(3, &[frame("TIT2", b"\0Title")]);
        bytes.truncate(bytes.len() - 2);
        let end = bytes.len() as u64;
        let result = read_id3v2(&mut Cursor::new(bytes), end, true, &mut Collector::new());
        assert!(matches!(result, Err(TagReadError::Format(_))));
    }

    #[test]
    fn genres_parse_like_music_metadata() {
        assert_eq!(parse_genre("(4)(RX)"), vec!["Disco", "Remix"]);
        assert_eq!(parse_genre("17"), vec!["Rock"]);
        assert_eq!(parse_genre("((Live)"), vec!["(Live)"]);
        assert_eq!(parse_genre("Garage"), vec!["Garage"]);
    }

    #[test]
    fn reads_id3v1_with_a_track_number() {
        let mut bytes = vec![0u8; 128];
        bytes[..3].copy_from_slice(b"TAG");
        bytes[3..8].copy_from_slice(b"Title");
        bytes[93..97].copy_from_slice(b"1999");
        bytes[126] = 7;
        bytes[127] = 17;
        let mut collector = Collector::new();
        read_id3v1(&bytes, &mut collector);
        let collected = collector.finish();
        assert_eq!(collected.title.as_deref(), Some("Title"));
        assert_eq!(collected.track_number, Some(7));
        assert_eq!(collected.year, Some(1999));
        assert_eq!(collected.genre.as_deref(), Some("Rock"));
    }
}
