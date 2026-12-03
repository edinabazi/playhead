//! MP3 files: ID3v2 tags at the start, the audio, then optional APE, Lyrics3 and ID3v1 tags.

use std::fs::File;

use super::id3v2::{tag_size, Tag};
use super::{
    find_trailing, read_exact_at, rewrite_trailing, unsupported, Segment, TagChanges, TagWriteError,
};

/// The ID3v2 tags at `offset` and after, edited, with the size they used to take.
pub fn edit_leading_id3v2(
    file: &mut File,
    mut offset: u64,
    length: u64,
    changes: &TagChanges,
) -> Result<(Vec<u8>, u64), TagWriteError> {
    let start = offset;
    let mut bytes = Vec::new();
    while offset + 10 <= length {
        let header = read_exact_at(file, offset, 10)?;
        let Some(size) = tag_size(&header) else {
            break;
        };
        if offset + size > length {
            return Err(unsupported("The file's ID3v2 tag is larger than the file."));
        }
        let raw = read_exact_at(file, offset, size as usize)?;
        let mut tag = Tag::parse(&raw).map_err(unsupported)?;
        tag.apply(changes);
        bytes.extend(tag.render_to_fit(size as usize));
        offset += size;
    }
    Ok((bytes, offset - start))
}

pub fn plan(
    file: &mut File,
    length: u64,
    changes: &TagChanges,
) -> Result<Vec<Segment>, TagWriteError> {
    let (mut leading, old_leading) = edit_leading_id3v2(file, 0, length, changes)?;
    if old_leading == 0 && changes.sets_anything() {
        // Like taglib, give a file without an ID3v2 tag one; v2.3 is the most widely read.
        let mut tag = Tag::new(3);
        tag.apply(changes);
        if !tag.is_empty() {
            leading = tag.render(None, super::id3v2::PADDING);
        }
    }
    let trailing = find_trailing(file, old_leading, length)?;
    let tail = rewrite_trailing(file, &trailing, length, changes)?;
    let mut segments = Vec::new();
    if !leading.is_empty() || old_leading > 0 {
        segments.push(Segment::Bytes(leading));
    }
    segments.push(Segment::Copy {
        from: old_leading,
        length: trailing.start - old_leading,
    });
    if !tail.is_empty() {
        segments.push(Segment::Bytes(tail));
    }
    Ok(segments)
}
