//! WAV files: RIFF chunks. Tags go in an "id3 " chunk, which is created when missing, and an
//! existing LIST INFO chunk is updated to match. Readers take the track number from INFO over
//! ID3, so it has to follow edits; INFO fields that are not there are not added.

use std::fs::File;

use super::id3v2::Tag;
use super::{latin1_lossy, read_exact_at, unsupported, Segment, TagChanges, TagWriteError};

struct Chunk {
    id: [u8; 4],
    offset: u64,
    /// The size from the chunk header, which may claim more than the file holds.
    size: u64,
    /// Bytes from the header to the end of the chunk and its pad byte, within the file.
    span: u64,
}

fn chunk_bytes(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(body.len() + 9);
    bytes.extend_from_slice(id);
    bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
    bytes.extend_from_slice(body);
    if body.len() % 2 == 1 {
        bytes.push(0);
    }
    bytes
}

/// The INFO list's sub-chunks.
struct Info {
    items: Vec<([u8; 4], Vec<u8>)>,
    utf8: bool,
}

impl Info {
    fn parse(body: &[u8], utf8: bool) -> Info {
        let mut items = Vec::new();
        let mut position = 4;
        while position + 8 <= body.len() {
            let id: [u8; 4] = body[position..position + 4].try_into().unwrap();
            let size =
                u32::from_le_bytes(body[position + 4..position + 8].try_into().unwrap()) as usize;
            let start = position + 8;
            let end = (start + size).min(body.len());
            items.push((id, body[start..end].to_vec()));
            position = start + size + size % 2;
        }
        Info { items, utf8 }
    }

    fn render(&self) -> Vec<u8> {
        let mut body = b"INFO".to_vec();
        for (id, value) in &self.items {
            body.extend(chunk_bytes(id, value));
        }
        chunk_bytes(b"LIST", &body)
    }

    /// Replaces the value of each existing item with one of these ids, or removes them when the
    /// value is empty. Missing items are not added.
    fn update(&mut self, ids: &[&[u8; 4]], value: &str) {
        let mut encoded = if self.utf8 {
            value.as_bytes().to_vec()
        } else {
            latin1_lossy(value)
        };
        encoded.push(0);
        if value.is_empty() {
            self.items.retain(|(id, _)| !ids.contains(&id));
        } else {
            for (id, existing) in &mut self.items {
                if ids.contains(&&*id) {
                    *existing = encoded.clone();
                }
            }
        }
    }

    fn apply(&mut self, changes: &TagChanges) {
        if let Some(title) = &changes.title {
            self.update(&[b"INAM", b"TITL"], title);
        }
        if let Some(artists) = &changes.artists {
            self.update(&[b"IART"], &artists.join("; "));
        }
        if let Some(album) = &changes.album {
            self.update(&[b"IPRD", b"IRPD"], album);
        }
        if let Some(genres) = &changes.genres {
            self.update(&[b"IGNR", b"GNRE"], &genres.join("; "));
        }
        if let Some(year) = changes.year {
            let text = if year > 0 {
                year.to_string()
            } else {
                String::new()
            };
            self.update(&[b"ICRD", b"YEAR"], &text);
        }
        if let Some(track) = changes.track {
            let text = if track > 0 {
                track.to_string()
            } else {
                String::new()
            };
            self.update(&[b"ITRK", b"IPRT"], &text);
        }
        if let Some(comment) = &changes.comment {
            self.update(&[b"ICMT"], comment);
        }
    }
}

pub fn plan(
    file: &mut File,
    length: u64,
    changes: &TagChanges,
) -> Result<Vec<Segment>, TagWriteError> {
    if length < 12 {
        return Err(unsupported("This is not a WAV file."));
    }
    let header = read_exact_at(file, 0, 12)?;
    if &header[..4] != b"RIFF" || &header[8..12] != b"WAVE" {
        return Err(unsupported("This is not a WAV file."));
    }
    let mut chunks = Vec::new();
    let mut position = 12;
    while position + 8 <= length {
        let chunk_header = read_exact_at(file, position, 8)?;
        let id: [u8; 4] = chunk_header[..4].try_into().unwrap();
        let size = u64::from(u32::from_le_bytes(chunk_header[4..8].try_into().unwrap()));
        let span = (8 + size + size % 2).min(length - position);
        chunks.push(Chunk {
            id,
            offset: position,
            size,
            span,
        });
        position += span;
    }
    if position < length {
        // A few stray bytes at the end; keep them where they are.
        chunks.push(Chunk {
            id: *b"    ",
            offset: position,
            size: 0,
            span: length - position,
        });
    }
    if chunks
        .iter()
        .any(|chunk| &chunk.id != b"    " && chunk.span < 8 + chunk.size)
    {
        // Anything written after a chunk that claims more bytes than the file has would be read
        // as part of it.
        return Err(unsupported("The WAV file's chunks are cut short."));
    }

    let utf8 = match chunks.iter().find(|chunk| &chunk.id == b"CSET") {
        Some(chunk) if chunk.size >= 2 => {
            let body = read_exact_at(file, chunk.offset + 8, 2)?;
            u16::from_le_bytes([body[0], body[1]]) == 65001
        }
        _ => false,
    };

    // The new bytes for each chunk that changes, by index.
    let mut replaced: Vec<Option<Vec<u8>>> = vec![None; chunks.len()];
    let mut has_id3 = false;
    for (index, chunk) in chunks.iter().enumerate() {
        match &chunk.id {
            b"id3 " | b"ID3 " => {
                has_id3 = true;
                let body = read_exact_at(file, chunk.offset + 8, chunk.size as usize)?;
                let mut tag = Tag::parse(&body).map_err(unsupported)?;
                tag.apply(changes);
                replaced[index] = Some(chunk_bytes(&chunk.id, &tag.render_to_fit(body.len())));
            }
            b"LIST" if chunk.size >= 4 => {
                let body = read_exact_at(file, chunk.offset + 8, chunk.size as usize)?;
                if &body[..4] == b"INFO" {
                    let mut info = Info::parse(&body, utf8);
                    info.apply(changes);
                    replaced[index] = Some(info.render());
                }
            }
            _ => {}
        }
    }
    let mut new_id3 = None;
    if !has_id3 && changes.sets_anything() {
        let mut tag = Tag::new(4);
        tag.apply(changes);
        if !tag.is_empty() {
            new_id3 = Some(chunk_bytes(b"id3 ", &tag.render(None, 0)));
        }
    }

    let mut segments = Vec::new();
    let mut body_size: u64 = 4;
    let last_unchanged_copy = chunks
        .iter()
        .enumerate()
        .rev()
        .find(|(index, _)| replaced[*index].is_none())
        .map(|(index, _)| index);
    let appending = new_id3.is_some();
    let count = chunks.len();
    for (index, chunk) in chunks.iter().enumerate() {
        if &chunk.id == b"    " && appending {
            // Stray bytes that belong to no chunk would hide the new chunk from readers.
            continue;
        }
        match replaced[index].take() {
            None => {
                segments.push(Segment::Copy {
                    from: chunk.offset,
                    length: chunk.span,
                });
                body_size += chunk.span;
                // An odd-sized last chunk may lack its pad byte; add it before anything follows.
                let followed = index + 1 < count || appending;
                if chunk.span == 8 + chunk.size && chunk.size % 2 == 1 && followed {
                    segments.push(Segment::Bytes(vec![0]));
                    body_size += 1;
                }
            }
            Some(mut bytes) => {
                // A chunk before the audio keeps its size, padded with a JUNK chunk, so the audio
                // does not have to move.
                let before_kept = last_unchanged_copy.is_some_and(|last| index < last);
                if before_kept
                    && (bytes.len() as u64) < chunk.span
                    && chunk.span - bytes.len() as u64 >= 8
                {
                    let filler = (chunk.span - bytes.len() as u64 - 8) as usize;
                    bytes.extend(chunk_bytes(b"JUNK", &vec![0; filler]));
                }
                body_size += bytes.len() as u64;
                segments.push(Segment::Bytes(bytes));
            }
        }
    }
    if let Some(bytes) = new_id3 {
        body_size += bytes.len() as u64;
        segments.push(Segment::Bytes(bytes));
    }
    let riff_size = u32::try_from(body_size)
        .map_err(|_| unsupported("The WAV file would be larger than 4 GB."))?;
    let mut riff = b"RIFF".to_vec();
    riff.extend_from_slice(&riff_size.to_le_bytes());
    riff.extend_from_slice(b"WAVE");
    segments.insert(0, Segment::Bytes(riff));
    Ok(segments)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_existing_info_items_only() {
        let mut body = b"INFO".to_vec();
        body.extend(chunk_bytes(b"INAM", b"Old\0"));
        body.extend(chunk_bytes(b"ITRK", b"7\0"));
        body.extend(chunk_bytes(b"ISFT", b"Lavf\0"));
        let mut info = Info::parse(&body, false);
        info.apply(&TagChanges {
            title: Some("Neue ü".into()),
            track: Some(5),
            album: Some("Not added".into()),
            ..Default::default()
        });
        assert_eq!(
            info.items,
            vec![
                (*b"INAM", b"Neue \xfc\0".to_vec()),
                (*b"ITRK", b"5\0".to_vec()),
                (*b"ISFT", b"Lavf\0".to_vec()),
            ]
        );
        info.apply(&TagChanges {
            track: Some(0),
            ..Default::default()
        });
        assert_eq!(info.items.len(), 2);
    }
}
