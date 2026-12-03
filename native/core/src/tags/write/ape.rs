//! Editing an APEv2 tag. Readers prefer it over ID3v2, so an MP3 that has one must be updated
//! with the rest.

use super::{number_keeping_total, TagChanges};

#[derive(Debug, Clone, PartialEq)]
struct Item {
    key: String,
    flags: u32,
    value: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ape {
    version: u32,
    flags: u32,
    has_header: bool,
    items: Vec<Item>,
}

const HAS_HEADER: u32 = 0x8000_0000;
const IS_HEADER: u32 = 0x2000_0000;
const BINARY: u32 = 0x2;

impl Ape {
    /// Parses a whole tag: optional header, items and footer.
    pub fn parse(bytes: &[u8]) -> Option<Ape> {
        let footer = bytes.get(bytes.len().checked_sub(32)?..)?;
        if &footer[..8] != b"APETAGEX" {
            return None;
        }
        let word = |at: usize| u32::from_le_bytes(footer[at..at + 4].try_into().unwrap());
        let (version, size, count, flags) = (word(8), word(12) as usize, word(16), word(20));
        let has_header = flags & HAS_HEADER != 0;
        let items_start = bytes.len().checked_sub(size)?;
        let mut position = items_start;
        let end = bytes.len() - 32;
        let mut items = Vec::new();
        for _ in 0..count {
            if position + 8 > end {
                return None;
            }
            let length =
                u32::from_le_bytes(bytes[position..position + 4].try_into().unwrap()) as usize;
            let item_flags =
                u32::from_le_bytes(bytes[position + 4..position + 8].try_into().unwrap());
            let key_start = position + 8;
            let key_end = key_start + bytes[key_start..end].iter().position(|byte| *byte == 0)?;
            let value_start = key_end + 1;
            if value_start + length > end {
                return None;
            }
            items.push(Item {
                key: String::from_utf8_lossy(&bytes[key_start..key_end]).into_owned(),
                flags: item_flags,
                value: bytes[value_start..value_start + length].to_vec(),
            });
            position = value_start + length;
        }
        Some(Ape {
            version,
            flags: flags & !(HAS_HEADER | IS_HEADER),
            has_header,
            items,
        })
    }

    pub fn render(&self) -> Vec<u8> {
        let mut items = Vec::new();
        for item in &self.items {
            items.extend_from_slice(&(item.value.len() as u32).to_le_bytes());
            items.extend_from_slice(&item.flags.to_le_bytes());
            items.extend_from_slice(item.key.as_bytes());
            items.push(0);
            items.extend_from_slice(&item.value);
        }
        let size = (items.len() + 32) as u32;
        let block = |flags: u32| {
            let mut block = Vec::with_capacity(32);
            block.extend_from_slice(b"APETAGEX");
            block.extend_from_slice(&self.version.to_le_bytes());
            block.extend_from_slice(&size.to_le_bytes());
            block.extend_from_slice(&(self.items.len() as u32).to_le_bytes());
            block.extend_from_slice(&flags.to_le_bytes());
            block.extend_from_slice(&[0; 8]);
            block
        };
        let header_flag = if self.has_header { HAS_HEADER } else { 0 };
        let mut bytes = Vec::new();
        if self.has_header {
            bytes.extend(block(self.flags | header_flag | IS_HEADER));
        }
        bytes.extend(items);
        bytes.extend(block(self.flags | header_flag));
        bytes
    }

    fn text_of(&self, key: &str) -> Option<String> {
        let item = self
            .items
            .iter()
            .find(|item| item.key.eq_ignore_ascii_case(key))?;
        Some(
            String::from_utf8_lossy(&item.value)
                .split('\0')
                .next()?
                .to_string(),
        )
    }

    /// Removes the items with one of these keys and puts `item`, if any, where the first was.
    fn replace(&mut self, keys: &[&str], item: Option<Item>) {
        let matches = |existing: &Item| {
            keys.iter()
                .any(|key| existing.key.eq_ignore_ascii_case(key))
        };
        let first = self.items.iter().position(matches);
        self.items.retain(|existing| !matches(existing));
        if let Some(item) = item {
            let at = first.unwrap_or(self.items.len());
            self.items.insert(at, item);
        }
    }

    fn set_text(&mut self, key: &str, values: &[String]) {
        let values: Vec<&str> = values
            .iter()
            .map(String::as_str)
            .filter(|value| !value.is_empty())
            .collect();
        // Keep the key's existing spelling so other tools find it where they left it.
        let name = self
            .items
            .iter()
            .find(|item| item.key.eq_ignore_ascii_case(key))
            .map_or(key.to_string(), |item| item.key.clone());
        let item = (!values.is_empty()).then(|| Item {
            key: name,
            flags: 0,
            value: values.join("\0").into_bytes(),
        });
        self.replace(&[key], item);
    }

    fn set_number(&mut self, key: &str, number: u32) {
        let values = if number > 0 {
            vec![number_keeping_total(number, self.text_of(key).as_deref())]
        } else {
            Vec::new()
        };
        self.set_text(key, &values);
    }

    pub fn apply(&mut self, changes: &TagChanges) {
        let one = |value: &String| std::slice::from_ref(value).to_vec();
        if let Some(title) = &changes.title {
            self.set_text("Title", &one(title));
        }
        if let Some(artists) = &changes.artists {
            self.set_text("Artist", artists);
            // Readers take the artist list from this too.
            if self.text_of("Artists").is_some() {
                self.set_text("Artists", artists);
            }
        }
        if let Some(album) = &changes.album {
            self.set_text("Album", &one(album));
        }
        if let Some(album_artists) = &changes.album_artists {
            self.set_text("Album Artist", album_artists);
        }
        if let Some(genres) = &changes.genres {
            self.set_text("Genre", genres);
        }
        if let Some(composers) = &changes.composers {
            self.set_text("Composer", composers);
        }
        if let Some(year) = changes.year {
            let values = if year > 0 {
                vec![year.to_string()]
            } else {
                Vec::new()
            };
            self.set_text("Year", &values);
        }
        if let Some(track) = changes.track {
            self.set_number("Track", track);
        }
        if let Some(disc) = changes.disc {
            self.set_number("Disc", disc);
        }
        if let Some(bpm) = changes.bpm {
            let values = if bpm > 0 {
                vec![bpm.to_string()]
            } else {
                Vec::new()
            };
            self.set_text("BPM", &values);
        }
        if let Some(comment) = &changes.comment {
            self.set_text("Comment", &one(comment));
        }
        if let Some(picture) = &changes.picture {
            let extension = match picture.mime_type.to_ascii_lowercase().as_str() {
                "image/png" => "png",
                "image/gif" => "gif",
                "image/webp" => "webp",
                _ => "jpg",
            };
            let mut value = format!("Cover Art (Front).{extension}\0").into_bytes();
            value.extend_from_slice(&picture.data);
            let covers: Vec<String> = self
                .items
                .iter()
                .filter(|item| item.key.to_ascii_lowercase().starts_with("cover art ("))
                .map(|item| item.key.clone())
                .collect();
            let keys: Vec<&str> = covers.iter().map(String::as_str).collect();
            self.replace(
                &keys,
                Some(Item {
                    key: "Cover Art (Front)".into(),
                    flags: BINARY,
                    value,
                }),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Ape {
        Ape {
            version: 2000,
            flags: 0,
            has_header: true,
            items: vec![
                Item {
                    key: "Title".into(),
                    flags: 0,
                    value: b"Old".to_vec(),
                },
                Item {
                    key: "TRACK".into(),
                    flags: 0,
                    value: b"6/12".to_vec(),
                },
                Item {
                    key: "Custom".into(),
                    flags: 0,
                    value: b"keep".to_vec(),
                },
            ],
        }
    }

    #[test]
    fn round_trips_and_edits_items() {
        let tag = sample();
        assert_eq!(Ape::parse(&tag.render()).unwrap(), tag);
        let mut edited = tag.clone();
        edited.apply(&TagChanges {
            title: Some(String::new()),
            track: Some(3),
            artists: Some(vec!["A".into(), "B".into()]),
            ..Default::default()
        });
        assert_eq!(
            edited.items,
            vec![
                Item {
                    key: "TRACK".into(),
                    flags: 0,
                    value: b"3/12".to_vec()
                },
                Item {
                    key: "Custom".into(),
                    flags: 0,
                    value: b"keep".to_vec()
                },
                Item {
                    key: "Artist".into(),
                    flags: 0,
                    value: b"A\0B".to_vec()
                },
            ]
        );
    }
}
