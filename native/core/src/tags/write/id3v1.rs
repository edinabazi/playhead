//! Updating an existing 128-byte ID3v1.1 tag. Readers take the track number from it over ID3v2,
//! so it must follow edits.

use super::{latin1_lossy, TagChanges};
use crate::tags::text::GENRES;

fn set_field(tag: &mut [u8; 128], start: usize, length: usize, text: &str) {
    let bytes = latin1_lossy(text);
    let field = &mut tag[start..start + length];
    field.fill(0);
    let count = bytes.len().min(length);
    field[..count].copy_from_slice(&bytes[..count]);
}

pub fn apply(tag: &mut [u8; 128], changes: &TagChanges) {
    if let Some(title) = &changes.title {
        set_field(tag, 3, 30, title);
    }
    if let Some(artists) = &changes.artists {
        set_field(tag, 33, 30, &artists.join("; "));
    }
    if let Some(album) = &changes.album {
        set_field(tag, 63, 30, album);
    }
    if let Some(year) = changes.year {
        let text = if year > 0 {
            year.to_string()
        } else {
            String::new()
        };
        set_field(tag, 93, 4, &text);
    }
    if let Some(comment) = &changes.comment {
        // ID3v1.1 keeps the last two comment bytes for a zero and the track number.
        let length = if tag[125] == 0 && tag[126] != 0 {
            28
        } else {
            30
        };
        set_field(tag, 97, length, comment);
    }
    if let Some(track) = changes.track {
        let number = u8::try_from(track).unwrap_or(0);
        if number > 0 || (tag[125] == 0 && tag[126] != 0) {
            tag[125] = 0;
            tag[126] = number;
        }
    }
    if let Some(genres) = &changes.genres {
        tag[127] = genres
            .first()
            .and_then(|genre| {
                GENRES
                    .iter()
                    .position(|name| name.eq_ignore_ascii_case(genre))
            })
            .map_or(255, |index| index as u8);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_fields_and_the_track_byte() {
        let mut tag = [0u8; 128];
        tag[..3].copy_from_slice(b"TAG");
        tag[3..8].copy_from_slice(b"Title");
        tag[97..104].copy_from_slice(b"comment");
        tag[127] = 255;
        apply(
            &mut tag,
            &TagChanges {
                title: Some("A much longer title that does not fit in thirty".into()),
                track: Some(9),
                genres: Some(vec!["jungle".into()]),
                ..Default::default()
            },
        );
        assert_eq!(&tag[3..33], b"A much longer title that does ");
        assert_eq!(&tag[97..104], b"comment");
        assert_eq!((tag[125], tag[126]), (0, 9));
        assert_eq!(GENRES[tag[127] as usize], "Jungle");
    }
}
