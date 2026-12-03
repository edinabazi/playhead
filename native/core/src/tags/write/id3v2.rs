//! Editing ID3v2.2, 2.3 and 2.4 tags frame by frame.
//!
//! Frames are kept as the bytes they were stored as, flags included, and only the frames for
//! edited fields are replaced. A tag stays at its version, so a v2.3 tag is not upgraded and
//! older readers keep working.

use super::{latin1, number_keeping_total, TagChanges};
use crate::tags::id3::remove_unsync_bytes;
use crate::tags::text::{decode_string, find_zero, trim_null_padding, Encoding};

/// Padding added when a tag outgrows its space, so later edits fit without moving the audio.
pub const PADDING: usize = 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub id: String,
    pub flags: u16,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    pub major: u8,
    pub frames: Vec<Frame>,
    /// Bytes after the last frame we could read that are not padding. Kept so nothing is lost.
    pub rest: Vec<u8>,
}

fn syncsafe(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .take(4)
        .fold(0, |size, byte| (size << 7) | usize::from(byte & 0x7f))
}

fn to_syncsafe(size: usize) -> [u8; 4] {
    [
        ((size >> 21) & 0x7f) as u8,
        ((size >> 14) & 0x7f) as u8,
        ((size >> 7) & 0x7f) as u8,
        (size & 0x7f) as u8,
    ]
}

/// The total size of the tag starting with this 10-byte header, footer included, or `None` when
/// it is not an ID3v2 header.
pub fn tag_size(header: &[u8]) -> Option<u64> {
    if header.len() < 10 || &header[..3] != b"ID3" {
        return None;
    }
    let footer = if header[3] == 4 && header[5] & 0x10 != 0 {
        10
    } else {
        0
    };
    Some(10 + syncsafe(&header[6..10]) as u64 + footer)
}

impl Tag {
    pub fn new(major: u8) -> Self {
        Tag {
            major,
            frames: Vec::new(),
            rest: Vec::new(),
        }
    }

    /// Parses a whole tag, header included.
    pub fn parse(bytes: &[u8]) -> Result<Tag, String> {
        let size = tag_size(bytes).ok_or("Not an ID3v2 tag.")? as usize;
        let major = bytes[3];
        let flags = bytes[5];
        if !(2..=4).contains(&major) {
            return Err(format!("ID3v2.{major} tags cannot be edited."));
        }
        if major == 2 && flags & 0x40 != 0 {
            return Err("Compressed ID3v2.2 tags cannot be edited.".into());
        }
        let end = (10 + syncsafe(&bytes[6..10])).min(bytes.len()).min(size);
        let mut body = bytes[10..end].to_vec();
        // In v2.3 and earlier the whole tag is unsynchronised; v2.4 marks it on each frame.
        if major < 4 && flags & 0x80 != 0 {
            body = remove_unsync_bytes(&body);
        }
        let mut position = 0;
        if major > 2 && flags & 0x40 != 0 && body.len() >= 4 {
            position = if major == 3 {
                4 + u32::from_be_bytes(body[..4].try_into().unwrap()) as usize
            } else {
                syncsafe(&body[..4])
            };
        }
        let id_length = if major == 2 { 3 } else { 4 };
        let header_length = if major == 2 { 6 } else { 10 };
        let mut frames = Vec::new();
        while position + header_length <= body.len() {
            let header = &body[position..position + header_length];
            if header[0] == 0 {
                position = body.len();
                break;
            }
            let id = &header[..id_length];
            if !id
                .iter()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
            {
                break;
            }
            let (size, frame_flags) = match major {
                2 => (
                    (usize::from(header[3]) << 16)
                        | (usize::from(header[4]) << 8)
                        | usize::from(header[5]),
                    0,
                ),
                3 => (
                    u32::from_be_bytes(header[4..8].try_into().unwrap()) as usize,
                    u16::from_be_bytes([header[8], header[9]]),
                ),
                _ => (
                    syncsafe(&header[4..8]),
                    u16::from_be_bytes([header[8], header[9]]),
                ),
            };
            let start = position + header_length;
            if start + size > body.len() {
                break;
            }
            frames.push(Frame {
                id: String::from_utf8_lossy(id).into_owned(),
                flags: frame_flags,
                body: body[start..start + size].to_vec(),
            });
            position = start + size;
        }
        let mut rest = body[position.min(body.len())..].to_vec();
        while rest.last() == Some(&0) {
            rest.pop();
        }
        Ok(Tag {
            major,
            frames,
            rest,
        })
    }

    /// The tag as bytes. With `fit`, it is padded to exactly that size when it fits in it;
    /// otherwise it gets `padding` bytes of padding.
    pub fn render(&self, fit: Option<usize>, padding: usize) -> Vec<u8> {
        let mut content = Vec::new();
        for frame in &self.frames {
            content.extend_from_slice(frame.id.as_bytes());
            let size = frame.body.len();
            match self.major {
                2 => {
                    content.extend_from_slice(&[(size >> 16) as u8, (size >> 8) as u8, size as u8])
                }
                3 => content.extend_from_slice(&(size as u32).to_be_bytes()),
                _ => content.extend_from_slice(&to_syncsafe(size)),
            }
            if self.major > 2 {
                content.extend_from_slice(&frame.flags.to_be_bytes());
            }
            content.extend_from_slice(&frame.body);
        }
        content.extend_from_slice(&self.rest);
        let needed = 10 + content.len();
        let total = match fit {
            Some(size) if size >= needed => size,
            _ => needed + padding,
        };
        let mut bytes = Vec::with_capacity(total);
        bytes.extend_from_slice(b"ID3");
        bytes.extend_from_slice(&[self.major, 0, 0]);
        bytes.extend_from_slice(&to_syncsafe(total - 10));
        bytes.extend(content);
        bytes.resize(total, 0);
        bytes
    }

    /// The tag padded to `size` when it fits, or with room to grow when it does not.
    pub fn render_to_fit(&self, size: usize) -> Vec<u8> {
        self.render(Some(size), PADDING)
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty() && self.rest.is_empty()
    }

    fn frame_id(&self, v22: &'static str, later: &'static str) -> &'static str {
        if self.major == 2 {
            v22
        } else {
            later
        }
    }

    /// The frame's content with its unsynchronisation, data length and group bytes removed, or
    /// `None` when it is compressed or encrypted.
    fn content(&self, frame: &Frame) -> Option<Vec<u8>> {
        match self.major {
            3 => {
                if frame.flags & 0x00c0 != 0 {
                    return None;
                }
                let skip = if frame.flags & 0x0020 != 0 { 1 } else { 0 };
                Some(frame.body.get(skip..)?.to_vec())
            }
            4 => {
                if frame.flags & 0x000c != 0 {
                    return None;
                }
                let mut skip = 0;
                if frame.flags & 0x0040 != 0 {
                    skip += 1;
                }
                if frame.flags & 0x0001 != 0 {
                    skip += 4;
                }
                let body = frame.body.get(skip..)?;
                Some(if frame.flags & 0x0002 != 0 {
                    remove_unsync_bytes(body)
                } else {
                    body.to_vec()
                })
            }
            _ => Some(frame.body.clone()),
        }
    }

    fn text_of(&self, id: &str) -> Option<String> {
        let frame = self.frames.iter().find(|frame| frame.id == id)?;
        let content = self.content(frame)?;
        let (&encoding, text) = content.split_first()?;
        let text = decode_string(text, Encoding::from_id3(encoding))?;
        Some(
            trim_null_padding(&text)
                .split('\0')
                .next()
                .unwrap_or("")
                .to_string(),
        )
    }

    /// Removes the frames marked in `remove` and puts `frame`, if any, where the first one was.
    fn replace_marked(&mut self, remove: &[bool], frame: Option<Frame>) {
        let first = remove.iter().position(|marked| *marked);
        let mut index = 0;
        self.frames.retain(|_| {
            let keep = !remove[index];
            index += 1;
            keep
        });
        if let Some(frame) = frame {
            // Frames before the first removed one did not move.
            let at = first.unwrap_or(self.frames.len());
            self.frames.insert(at, frame);
        }
    }

    /// Removes every frame with one of these ids and puts `frame`, if any, where the first was.
    fn replace(&mut self, ids: &[&str], frame: Option<Frame>) {
        let remove: Vec<bool> = self
            .frames
            .iter()
            .map(|existing| ids.contains(&existing.id.as_str()))
            .collect();
        self.replace_marked(&remove, frame);
    }

    fn text_frame(&self, id: &str, values: &[String]) -> Option<Frame> {
        let values: Vec<&str> = values
            .iter()
            .map(String::as_str)
            .filter(|value| !value.is_empty())
            .collect();
        if values.is_empty() {
            return None;
        }
        // v2.4 separates values with a null. Earlier versions have no separator: these artist
        // fields are read as split on "/", and other fields on a null as v2.4 readers do.
        let separator =
            if self.major < 4 && matches!(id, "TPE1" | "TPE2" | "TCOM" | "TP1" | "TP2" | "TCM") {
                "/"
            } else {
                "\0"
            };
        let text = values.join(separator);
        let mut body = Vec::with_capacity(text.len() + 3);
        match latin1(&text) {
            Some(bytes) => {
                body.push(0);
                body.extend(bytes);
            }
            None if self.major == 4 => {
                body.push(3);
                body.extend_from_slice(text.as_bytes());
            }
            None => {
                body.extend_from_slice(&[1, 0xff, 0xfe]);
                body.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
            }
        }
        Some(Frame {
            id: id.to_string(),
            flags: 0,
            body,
        })
    }

    fn set_text(&mut self, ids: &[&str], id: &str, values: &[String]) {
        let frame = self.text_frame(id, values);
        self.replace(ids, frame);
    }

    fn set_number(&mut self, id: &str, number: u32) {
        let frame = (number > 0)
            .then(|| number_keeping_total(number, self.text_of(id).as_deref()))
            .and_then(|text| self.text_frame(id, &[text]));
        self.replace(&[id], frame);
    }

    /// Whether a comment frame has an empty description, which is the one the editor shows.
    fn is_plain_comment(&self, frame: &Frame) -> bool {
        let Some(content) = self.content(frame) else {
            return false;
        };
        if content.len() < 4 {
            return true;
        }
        let encoding = Encoding::from_id3(content[0]);
        let rest = &content[4..];
        let end = find_zero(rest, encoding);
        decode_string(&rest[..end], encoding)
            .map(|description| {
                description
                    .trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace())
                    .is_empty()
            })
            .unwrap_or(false)
    }

    fn comment_frame(&self, text: &str) -> Option<Frame> {
        if text.is_empty() {
            return None;
        }
        let mut body = Vec::new();
        match latin1(text) {
            Some(bytes) => {
                body.extend_from_slice(&[0, b'e', b'n', b'g', 0]);
                body.extend(bytes);
            }
            None if self.major == 4 => {
                body.extend_from_slice(&[3, b'e', b'n', b'g', 0]);
                body.extend_from_slice(text.as_bytes());
            }
            None => {
                body.extend_from_slice(&[1, b'e', b'n', b'g', 0xff, 0xfe, 0, 0, 0xff, 0xfe]);
                body.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
            }
        }
        Some(Frame {
            id: self.frame_id("COM", "COMM").to_string(),
            flags: 0,
            body,
        })
    }

    fn picture_frame(&self, mime_type: &str, data: &[u8]) -> Frame {
        let mut body = vec![0];
        if self.major == 2 {
            let format = match mime_type.to_ascii_lowercase().as_str() {
                "image/jpeg" | "image/jpg" => "JPG".to_string(),
                "image/png" => "PNG".to_string(),
                other => {
                    let subtype = other.rsplit('/').next().unwrap_or("").to_ascii_uppercase();
                    format!("{subtype:\0<3}").chars().take(3).collect()
                }
            };
            body.extend_from_slice(format.as_bytes());
        } else {
            body.extend(super::latin1_lossy(mime_type));
            body.push(0);
        }
        body.push(3);
        body.extend_from_slice(b"Cover\0");
        body.extend_from_slice(data);
        Frame {
            id: self.frame_id("PIC", "APIC").to_string(),
            flags: 0,
            body,
        }
    }

    /// A TXXX frame's description, upper-cased as readers match it.
    fn user_text_key(&self, frame: &Frame) -> Option<String> {
        if frame.id != "TXXX" {
            return None;
        }
        let content = self.content(frame)?;
        let (&encoding, rest) = content.split_first()?;
        let encoding = Encoding::from_id3(encoding);
        let end = find_zero(rest, encoding);
        Some(decode_string(&rest[..end], encoding)?.to_uppercase())
    }

    fn user_text_frame(&self, description: &str, value: &str) -> Frame {
        let mut body = Vec::new();
        match (latin1(description), latin1(value)) {
            (Some(description), Some(value)) => {
                body.push(0);
                body.extend(description);
                body.push(0);
                body.extend(value);
            }
            _ if self.major == 4 => {
                body.push(3);
                body.extend_from_slice(description.as_bytes());
                body.push(0);
                body.extend_from_slice(value.as_bytes());
            }
            _ => {
                body.push(1);
                for (index, text) in [description, value].into_iter().enumerate() {
                    body.extend_from_slice(&[0xff, 0xfe]);
                    body.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
                    if index == 0 {
                        body.extend_from_slice(&[0, 0]);
                    }
                }
            }
        }
        Frame {
            id: "TXXX".into(),
            flags: 0,
            body,
        }
    }

    /// Replaces the TXXX frames with this description, if there are any, with one frame per
    /// value. Readers take some fields from them too (STYLE as genre, ARTISTS as artists), so
    /// they have to follow edits of those fields.
    fn set_existing_user_text(&mut self, key: &str, values: &[String]) {
        let remove: Vec<bool> = self
            .frames
            .iter()
            .map(|frame| self.user_text_key(frame).as_deref() == Some(key))
            .collect();
        let Some(first) = remove.iter().position(|marked| *marked) else {
            return;
        };
        // Keep the description as it was spelled.
        let description = {
            let content = self.content(&self.frames[first]).unwrap_or_default();
            let encoding = Encoding::from_id3(content.first().copied().unwrap_or(0));
            let rest = content.get(1..).unwrap_or_default();
            decode_string(&rest[..find_zero(rest, encoding)], encoding)
                .unwrap_or_else(|| key.to_string())
        };
        let description = description.trim_start_matches('\u{feff}').to_string();
        let frames: Vec<Frame> = values
            .iter()
            .filter(|value| !value.is_empty())
            .map(|value| self.user_text_frame(&description, value))
            .collect();
        self.replace_marked(&remove, None);
        let at = first.min(self.frames.len());
        self.frames.splice(at..at, frames);
    }

    pub fn apply(&mut self, changes: &TagChanges) {
        let v22 = self.major == 2;
        let id = move |old: &'static str, later: &'static str| if v22 { old } else { later };
        if let Some(title) = &changes.title {
            let tit2 = id("TT2", "TIT2");
            self.set_text(&[tit2], tit2, std::slice::from_ref(title));
        }
        if let Some(artists) = &changes.artists {
            let tpe1 = id("TP1", "TPE1");
            self.set_text(&[tpe1], tpe1, artists);
            for key in ["ARTISTS", "DISCOGS_ARTISTS", "DISCOGS_ARTIST_NAME"] {
                self.set_existing_user_text(key, artists);
            }
        }
        if let Some(album) = &changes.album {
            let talb = id("TAL", "TALB");
            self.set_text(&[talb], talb, std::slice::from_ref(album));
        }
        if let Some(album_artists) = &changes.album_artists {
            let tpe2 = id("TP2", "TPE2");
            self.set_text(&[tpe2], tpe2, album_artists);
            self.set_existing_user_text("DISCOGS_ALBUM_ARTISTS", album_artists);
        }
        if let Some(genres) = &changes.genres {
            let tcon = id("TCO", "TCON");
            self.set_text(&[tcon], tcon, genres);
            // Styles are read as genres; the edited list replaces both.
            self.set_existing_user_text("STYLE", &[]);
        }
        if let Some(composers) = &changes.composers {
            let tcom = id("TCM", "TCOM");
            self.set_text(&[tcom], tcom, composers);
        }
        if let Some(year) = changes.year {
            let ids: &[&str] = if self.major == 2 {
                &["TYE", "TDR"]
            } else {
                &["TYER", "TDRC", "TDRV"]
            };
            let target = match self.major {
                2 => "TYE",
                3 => "TYER",
                _ => "TDRC",
            };
            let values = if year > 0 {
                vec![year.to_string()]
            } else {
                Vec::new()
            };
            self.set_text(ids, target, &values);
            self.set_existing_user_text("DISCOGS_RELEASED", &values);
        }
        if let Some(track) = changes.track {
            self.set_number(id("TRK", "TRCK"), track);
        }
        if let Some(disc) = changes.disc {
            self.set_number(id("TPA", "TPOS"), disc);
        }
        if let Some(bpm) = changes.bpm {
            let tbpm = id("TBP", "TBPM");
            let values = if bpm > 0 {
                vec![bpm.to_string()]
            } else {
                Vec::new()
            };
            self.set_text(&[tbpm], tbpm, &values);
        }
        if let Some(comment) = &changes.comment {
            let comm = id("COM", "COMM");
            let frame = self.comment_frame(comment);
            let remove: Vec<bool> = self
                .frames
                .iter()
                .map(|existing| existing.id == comm && self.is_plain_comment(existing))
                .collect();
            self.replace_marked(&remove, frame);
        }
        if let Some(picture) = &changes.picture {
            let apic = id("PIC", "APIC");
            let frame = self.picture_frame(&picture.mime_type, &picture.data);
            self.replace(&[apic], Some(frame));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tags::write::{latin1, Picture};

    fn text(id: &str, value: &str) -> Frame {
        let mut body = vec![0];
        body.extend_from_slice(value.as_bytes());
        Frame {
            id: id.into(),
            flags: 0,
            body,
        }
    }

    fn user_text(description: &str, value: &str) -> Frame {
        let mut body = vec![0];
        body.extend_from_slice(description.as_bytes());
        body.push(0);
        body.extend_from_slice(value.as_bytes());
        Frame {
            id: "TXXX".into(),
            flags: 0,
            body,
        }
    }

    #[test]
    fn updates_user_text_frames_readers_take_fields_from() {
        let mut tag = Tag::new(3);
        tag.frames = vec![
            user_text("Style", "Halftime"),
            user_text("STYLE", "Bass"),
            user_text("Artists", "P"),
            user_text("ARTISTS", "Q"),
            user_text("CATALOG", "X1"),
            text("TCON", "Electronic"),
        ];
        tag.apply(&TagChanges {
            genres: Some(vec!["Dub".into()]),
            artists: Some(vec!["A".into(), "Bé".into()]),
            ..Default::default()
        });
        let mut b = vec![0, b'A', b'r', b't', b'i', b's', b't', b's', 0, b'B'];
        b.push(0xe9);
        assert_eq!(
            tag.frames,
            vec![
                user_text("Artists", "A"),
                Frame {
                    id: "TXXX".into(),
                    flags: 0,
                    body: b
                },
                user_text("CATALOG", "X1"),
                text("TCON", "Dub"),
                Frame {
                    id: "TPE1".into(),
                    flags: 0,
                    body: vec![0, b'A', b'/', b'B', 0xe9]
                },
            ]
        );
    }

    #[test]
    fn edits_only_the_changed_frames_and_keeps_the_rest() {
        let mut tag = Tag::new(3);
        tag.frames = vec![
            text("TIT2", "Old"),
            Frame {
                id: "WCOP".into(),
                flags: 0,
                body: vec![3, 1, 2],
            },
            text("TRCK", "3/12"),
            text("TYER", "1997"),
            text("TPE1", "Alpha"),
        ];
        let original = tag.clone();
        tag.apply(&TagChanges {
            title: Some("Neue Titel ü".into()),
            track: Some(5),
            artists: Some(vec!["A".into(), "B".into()]),
            ..Default::default()
        });
        let mut title = vec![0];
        title.extend(latin1("Neue Titel ü").unwrap());
        assert_eq!(
            tag.frames[0],
            Frame {
                id: "TIT2".into(),
                flags: 0,
                body: title
            }
        );
        assert_eq!(tag.frames[1], original.frames[1]);
        assert_eq!(tag.frames[2], text("TRCK", "5/12"));
        assert_eq!(tag.frames[3], original.frames[3]);
        assert_eq!(tag.frames[4], text("TPE1", "A/B"));

        let bytes = tag.render(None, 0);
        assert_eq!(Tag::parse(&bytes).unwrap(), tag);
    }

    #[test]
    fn removes_cleared_fields_and_uses_utf16_in_v23() {
        let mut tag = Tag::new(3);
        tag.frames = vec![
            text("TIT2", "Old"),
            text("TYER", "1997"),
            text("TDRC", "1997-01-01"),
        ];
        tag.apply(&TagChanges {
            title: Some("日本".into()),
            year: Some(0),
            ..Default::default()
        });
        assert_eq!(tag.frames.len(), 1);
        assert_eq!(tag.frames[0].body[..3], [1, 0xff, 0xfe]);
    }

    #[test]
    fn writes_v24_values_with_null_separators_and_replaces_pictures() {
        let mut tag = Tag::new(4);
        tag.frames = vec![
            Frame {
                id: "APIC".into(),
                flags: 0x0003,
                body: vec![1, 2, 3],
            },
            text("TCON", "Old"),
        ];
        tag.apply(&TagChanges {
            genres: Some(vec!["X".into(), "Y".into()]),
            picture: Some(Picture {
                mime_type: "image/png".into(),
                data: vec![9, 9],
            }),
            ..Default::default()
        });
        assert_eq!(tag.frames[0].id, "APIC");
        assert_eq!(tag.frames[0].flags, 0);
        assert!(tag.frames[0].body.ends_with(&[9, 9]));
        assert_eq!(tag.frames[1], text("TCON", "X\0Y"));
    }

    #[test]
    fn keeps_bytes_it_cannot_read_and_fits_the_old_size() {
        let mut bytes = b"ID3\x03\x00\x00\x00\x00\x00\x30".to_vec();
        bytes.extend_from_slice(b"TIT2\x00\x00\x00\x02\x00\x00\x00A");
        bytes.extend_from_slice(b"\x01\x02junk");
        bytes.resize(10 + 0x30, 0);
        let tag = Tag::parse(&bytes).unwrap();
        assert_eq!(tag.frames.len(), 1);
        assert_eq!(tag.rest, b"\x01\x02junk");
        assert_eq!(tag.render_to_fit(bytes.len()), bytes);
    }
}
