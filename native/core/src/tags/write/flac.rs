//! FLAC files: optional ID3v2 tags, "fLaC", metadata blocks, the audio frames, then optional
//! APE and ID3v1 tags. Vorbis comments carry the tags; pictures live in PICTURE blocks.

use std::fs::File;
use std::io::Cursor;

use super::mpeg::edit_leading_id3v2;
use super::{
    find_trailing, number_keeping_total, read_exact_at, rewrite_trailing, unsupported, Segment,
    TagChanges, TagWriteError,
};

const STREAMINFO: u8 = 0;
const PADDING: u8 = 1;
const VORBIS_COMMENT: u8 = 4;
const PICTURE: u8 = 6;
/// Padding left after the metadata when it has to be rebuilt, so later edits fit in place.
const NEW_PADDING: usize = 8192;

struct Block {
    kind: u8,
    body: Vec<u8>,
}

/// A Vorbis comment block: the vendor string and the raw "KEY=value" entries.
struct Comments {
    vendor: Vec<u8>,
    entries: Vec<Vec<u8>>,
}

impl Comments {
    fn parse(body: &[u8]) -> Option<Comments> {
        let mut position = 0;
        let read_u32 = |position: &mut usize| -> Option<usize> {
            let bytes = body.get(*position..*position + 4)?;
            *position += 4;
            Some(u32::from_le_bytes(bytes.try_into().unwrap()) as usize)
        };
        let vendor_length = read_u32(&mut position)?;
        let vendor = body.get(position..position + vendor_length)?.to_vec();
        position += vendor_length;
        let count = read_u32(&mut position)?;
        let mut entries = Vec::with_capacity(count.min(4096));
        for _ in 0..count {
            let length = read_u32(&mut position)?;
            entries.push(body.get(position..position + length)?.to_vec());
            position += length;
        }
        Some(Comments { vendor, entries })
    }

    fn render(&self) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&(self.vendor.len() as u32).to_le_bytes());
        body.extend_from_slice(&self.vendor);
        body.extend_from_slice(&(self.entries.len() as u32).to_le_bytes());
        for entry in &self.entries {
            body.extend_from_slice(&(entry.len() as u32).to_le_bytes());
            body.extend_from_slice(entry);
        }
        body
    }

    fn key_of(entry: &[u8]) -> &[u8] {
        let end = entry
            .iter()
            .position(|byte| *byte == b'=')
            .unwrap_or(entry.len());
        &entry[..end]
    }

    fn has_key(entry: &[u8], keys: &[&str]) -> bool {
        let key = Self::key_of(entry);
        keys.iter()
            .any(|candidate| key.eq_ignore_ascii_case(candidate.as_bytes()))
    }

    fn value_of(&self, key: &str) -> Option<String> {
        let entry = self
            .entries
            .iter()
            .find(|entry| Self::has_key(entry, &[key]))?;
        let value = entry.get(Self::key_of(entry).len() + 1..)?;
        Some(String::from_utf8_lossy(value).into_owned())
    }

    /// Removes the entries with one of these keys and writes `key` with each value where the first
    /// one was.
    fn set(&mut self, remove: &[&str], key: &str, values: &[String]) {
        let first = self
            .entries
            .iter()
            .position(|entry| Self::has_key(entry, remove));
        self.entries.retain(|entry| !Self::has_key(entry, remove));
        let new: Vec<Vec<u8>> = values
            .iter()
            .filter(|value| !value.is_empty())
            .map(|value| format!("{key}={value}").into_bytes())
            .collect();
        let at = first.unwrap_or(self.entries.len());
        self.entries.splice(at..at, new);
    }

    /// Like `set`, but only when the file already has this key: readers take some fields from
    /// these too (ARTISTS as artists), so they have to follow edits of those fields.
    fn set_existing(&mut self, key: &str, values: &[String]) {
        if self
            .entries
            .iter()
            .any(|entry| Self::has_key(entry, &[key]))
        {
            self.set(&[key], key, values);
        }
    }

    fn set_number(&mut self, key: &str, number: u32) {
        let values = if number > 0 {
            vec![number_keeping_total(number, self.value_of(key).as_deref())]
        } else {
            Vec::new()
        };
        self.set(&[key], key, &values);
    }

    fn apply(&mut self, changes: &TagChanges) {
        let one = |value: &String| vec![value.clone()];
        if let Some(title) = &changes.title {
            self.set(&["TITLE"], "TITLE", &one(title));
        }
        if let Some(artists) = &changes.artists {
            self.set(&["ARTIST"], "ARTIST", artists);
            for key in ["ARTISTS", "DISCOGS_ARTISTS", "DISCOGS_ARTIST_NAME"] {
                self.set_existing(key, artists);
            }
        }
        if let Some(album) = &changes.album {
            self.set(&["ALBUM"], "ALBUM", &one(album));
        }
        if let Some(album_artists) = &changes.album_artists {
            self.set(
                &["ALBUMARTIST", "ALBUM ARTIST"],
                "ALBUMARTIST",
                album_artists,
            );
            self.set_existing("DISCOGS_ALBUM_ARTISTS", album_artists);
        }
        if let Some(genres) = &changes.genres {
            // Styles are read as genres; the edited list replaces both.
            self.set(&["GENRE", "STYLE"], "GENRE", genres);
        }
        if let Some(composers) = &changes.composers {
            self.set(&["COMPOSER"], "COMPOSER", composers);
        }
        if let Some(year) = changes.year {
            let values = if year > 0 {
                vec![year.to_string()]
            } else {
                Vec::new()
            };
            self.set(&["DATE", "YEAR"], "DATE", &values);
            self.set_existing("DISCOGS_RELEASED", &values);
        }
        if let Some(track) = changes.track {
            self.set_number("TRACKNUMBER", track);
        }
        if let Some(disc) = changes.disc {
            self.set_number("DISCNUMBER", disc);
        }
        if let Some(bpm) = changes.bpm {
            let values = if bpm > 0 {
                vec![bpm.to_string()]
            } else {
                Vec::new()
            };
            self.set(&["BPM", "TEMPO"], "BPM", &values);
        }
        if let Some(comment) = &changes.comment {
            self.set(&["COMMENT"], "COMMENT", &one(comment));
        }
        if changes.picture.is_some() {
            // Pictures move to a PICTURE block; drop the ones stored as comments.
            self.set(
                &["METADATA_BLOCK_PICTURE", "COVERART"],
                "METADATA_BLOCK_PICTURE",
                &[],
            );
        }
    }
}

fn picture_block(mime_type: &str, data: &[u8]) -> Vec<u8> {
    let (width, height) = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok())
        .unwrap_or((0, 0));
    let description = b"Cover";
    let mut body = Vec::with_capacity(data.len() + 64);
    body.extend_from_slice(&3u32.to_be_bytes());
    body.extend_from_slice(&(mime_type.len() as u32).to_be_bytes());
    body.extend_from_slice(mime_type.as_bytes());
    body.extend_from_slice(&(description.len() as u32).to_be_bytes());
    body.extend_from_slice(description);
    body.extend_from_slice(&width.to_be_bytes());
    body.extend_from_slice(&height.to_be_bytes());
    body.extend_from_slice(&24u32.to_be_bytes());
    body.extend_from_slice(&0u32.to_be_bytes());
    body.extend_from_slice(&(data.len() as u32).to_be_bytes());
    body.extend_from_slice(data);
    body
}

fn render_blocks(blocks: &[Block], padding: Option<usize>) -> Result<Vec<u8>, TagWriteError> {
    let mut bytes = b"fLaC".to_vec();
    let count = blocks.len() + usize::from(padding.is_some());
    for (index, block) in blocks.iter().enumerate() {
        if block.body.len() >= 1 << 24 {
            return Err(unsupported(
                "A FLAC metadata block cannot be larger than 16 MB.",
            ));
        }
        let last = if index + 1 == count { 0x80 } else { 0 };
        let size = block.body.len() as u32;
        bytes.push(last | block.kind);
        bytes.extend_from_slice(&size.to_be_bytes()[1..]);
        bytes.extend_from_slice(&block.body);
    }
    if let Some(padding) = padding {
        bytes.push(0x80 | PADDING);
        bytes.extend_from_slice(&(padding as u32).to_be_bytes()[1..]);
        bytes.resize(bytes.len() + padding, 0);
    }
    Ok(bytes)
}

pub fn plan(
    file: &mut File,
    length: u64,
    changes: &TagChanges,
) -> Result<Vec<Segment>, TagWriteError> {
    let (id3, start) = edit_leading_id3v2(file, 0, length, changes)?;
    if start + 4 > length || read_exact_at(file, start, 4)? != b"fLaC" {
        return Err(unsupported("This is not a FLAC file."));
    }
    let mut blocks = Vec::new();
    let mut position = start + 4;
    loop {
        if position + 4 > length {
            return Err(unsupported("The file's FLAC metadata is cut short."));
        }
        let header = read_exact_at(file, position, 4)?;
        let size = u64::from(u32::from_be_bytes([0, header[1], header[2], header[3]]));
        if position + 4 + size > length {
            return Err(unsupported("The file's FLAC metadata is cut short."));
        }
        let kind = header[0] & 0x7f;
        if kind != PADDING {
            let body = read_exact_at(file, position + 4, size as usize)?;
            blocks.push(Block { kind, body });
        }
        position += 4 + size;
        if header[0] & 0x80 != 0 {
            break;
        }
    }
    if blocks.first().map(|block| block.kind) != Some(STREAMINFO) {
        return Err(unsupported(
            "The file's FLAC metadata does not start with STREAMINFO.",
        ));
    }
    let metadata_end = position;

    let comments_index = match blocks.iter().position(|block| block.kind == VORBIS_COMMENT) {
        Some(index) => index,
        None => {
            blocks.insert(
                1,
                Block {
                    kind: VORBIS_COMMENT,
                    body: Comments {
                        vendor: b"Playhead".to_vec(),
                        entries: Vec::new(),
                    }
                    .render(),
                },
            );
            1
        }
    };
    let mut comments = Comments::parse(&blocks[comments_index].body)
        .ok_or_else(|| unsupported("The file's Vorbis comments could not be read."))?;
    comments.apply(changes);
    blocks[comments_index].body = comments.render();
    if let Some(picture) = &changes.picture {
        let first = blocks.iter().position(|block| block.kind == PICTURE);
        blocks.retain(|block| block.kind != PICTURE);
        let at = first.unwrap_or(blocks.len());
        blocks.insert(
            at,
            Block {
                kind: PICTURE,
                body: picture_block(&picture.mime_type, &picture.data),
            },
        );
    }

    // Fit the new metadata in the old space with a padding block, if it can be done.
    let old_size = (metadata_end - start) as usize;
    let unpadded = render_blocks(&blocks, None)?.len();
    let metadata = if unpadded == old_size {
        render_blocks(&blocks, None)?
    } else if unpadded + 4 <= old_size {
        render_blocks(&blocks, Some(old_size - unpadded - 4))?
    } else {
        render_blocks(&blocks, Some(NEW_PADDING))?
    };

    let trailing = find_trailing(file, metadata_end, length)?;
    let tail = rewrite_trailing(file, &trailing, length, changes)?;
    let mut segments = Vec::new();
    if !id3.is_empty() {
        segments.push(Segment::Bytes(id3));
    }
    segments.push(Segment::Bytes(metadata));
    segments.push(Segment::Copy {
        from: metadata_end,
        length: trailing.start - metadata_end,
    });
    if !tail.is_empty() {
        segments.push(Segment::Bytes(tail));
    }
    Ok(segments)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_comments_keeping_other_entries_and_totals() {
        let mut comments = Comments {
            vendor: b"x".to_vec(),
            entries: vec![
                b"title=Old".to_vec(),
                b"ALBUM ARTIST=Old".to_vec(),
                b"TRACKNUMBER=3/12".to_vec(),
                b"ENCODER=keep".to_vec(),
                b"ARTIST=One".to_vec(),
                b"ARTIST=Two".to_vec(),
                b"STYLE=Bass".to_vec(),
                b"GENRE=Electronic".to_vec(),
                b"Artists=One".to_vec(),
            ],
        };
        comments.apply(&TagChanges {
            title: Some("New".into()),
            album_artists: Some(vec!["AA".into()]),
            track: Some(5),
            artists: Some(vec!["A".into(), "B".into()]),
            genres: Some(vec!["Dub".into()]),
            ..Default::default()
        });
        let entries: Vec<String> = comments
            .entries
            .iter()
            .map(|entry| String::from_utf8(entry.clone()).unwrap())
            .collect();
        assert_eq!(
            entries,
            [
                "TITLE=New",
                "ALBUMARTIST=AA",
                "TRACKNUMBER=5/12",
                "ENCODER=keep",
                "ARTIST=A",
                "ARTIST=B",
                "GENRE=Dub",
                "ARTISTS=A",
                "ARTISTS=B",
            ]
        );
        let parsed = Comments::parse(&comments.render()).unwrap();
        assert_eq!(parsed.entries, comments.entries);
    }
}
