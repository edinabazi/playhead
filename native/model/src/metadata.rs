//! The metadata editor's form (`MetadataDialog.tsx`, `metadata.ts`): the editable fields read
//! from a file's tags and the tag changes a save writes. Only edited fields are rewritten, so
//! untouched tags keep their exact stored form.

use playhead_core::tags::{Picture, TagChanges, TrackTags};

pub const SAVE_UNSUPPORTED: &str = "Saving is currently supported for MP3, FLAC, and WAV files.";

/// Whether the editor can write this file's tags.
pub fn can_save(path: &str) -> bool {
    let lower = path.to_lowercase();
    [".mp3", ".flac", ".wav"]
        .iter()
        .any(|extension| lower.ends_with(extension))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MetadataField {
    Title,
    Artist,
    Album,
    AlbumArtist,
    Genre,
    Year,
    Track,
    Disc,
    Composer,
    Bpm,
    Comment,
}

impl MetadataField {
    /// The two-column grid, in order; Comment sits under it on its own.
    pub const GRID: [Self; 10] = [
        Self::Title,
        Self::Artist,
        Self::Album,
        Self::AlbumArtist,
        Self::Genre,
        Self::Year,
        Self::Track,
        Self::Disc,
        Self::Composer,
        Self::Bpm,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::Album => "Album",
            Self::AlbumArtist => "Album artist",
            Self::Genre => "Genre",
            Self::Year => "Year",
            Self::Track => "Track",
            Self::Disc => "Disc",
            Self::Composer => "Composer",
            Self::Bpm => "BPM",
            Self::Comment => "Comment",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MetadataForm {
    values: [String; 11],
}

fn index(field: MetadataField) -> usize {
    field as usize
}

/// A number as JavaScript's `String(value)` writes it.
fn number_text(value: Option<f64>) -> String {
    match value {
        Some(value) if value.is_finite() && value.fract() == 0.0 => format!("{}", value as i64),
        Some(value) if value.is_finite() => format!("{value}"),
        _ => String::new(),
    }
}

/// Splits "A, B; C" into its names.
fn split_list(value: &str) -> Vec<String> {
    value
        .split([';', ','])
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(String::from)
        .collect()
}

/// Zero (which removes the field) unless the text starts with a positive number.
fn tag_number(value: &str) -> u32 {
    let digits: String = value
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits
        .parse::<u64>()
        .map_or(0, |number| number.min(u64::from(u32::MAX)) as u32)
}

impl MetadataForm {
    pub fn from_tags(tags: &TrackTags) -> Self {
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        let mut form = Self::default();
        let mut set = |field, value| form.values[index(field)] = value;
        set(MetadataField::Title, text(&tags.title));
        set(MetadataField::Artist, text(&tags.artist));
        set(MetadataField::Album, text(&tags.album));
        set(MetadataField::AlbumArtist, text(&tags.album_artist));
        set(MetadataField::Genre, text(&tags.genre));
        set(
            MetadataField::Year,
            number_text(tags.year.map(|y| y as f64)),
        );
        set(
            MetadataField::Track,
            number_text(tags.track_number.map(f64::from)),
        );
        set(
            MetadataField::Disc,
            number_text(tags.disk_number.map(f64::from)),
        );
        set(MetadataField::Composer, text(&tags.composer));
        set(MetadataField::Bpm, number_text(tags.bpm));
        set(MetadataField::Comment, text(&tags.comment));
        form
    }

    pub fn get(&self, field: MetadataField) -> &str {
        &self.values[index(field)]
    }

    pub fn set(&mut self, field: MetadataField, value: String) {
        self.values[index(field)] = value;
    }

    fn cleaned(&self) -> Self {
        Self {
            values: self.values.clone().map(|value| value.trim().to_string()),
        }
    }

    /// What a save writes: the fields that differ from `previous` (the file as it is now) and
    /// a new cover when one was chosen.
    pub fn changes(&self, previous: &Self, picture: Option<Picture>) -> TagChanges {
        let (next, before) = (self.cleaned(), previous.cleaned());
        let changed = |field| next.get(field) != before.get(field);
        let text = |field| next.get(field).to_string();
        let list = |field| split_list(next.get(field));
        let number = |field| tag_number(next.get(field));
        use MetadataField::*;
        TagChanges {
            title: changed(Title).then(|| text(Title)),
            artists: changed(Artist).then(|| list(Artist)),
            album: changed(Album).then(|| text(Album)),
            album_artists: changed(AlbumArtist).then(|| list(AlbumArtist)),
            genres: changed(Genre).then(|| list(Genre)),
            year: changed(Year).then(|| number(Year)),
            track: changed(Track).then(|| number(Track)),
            disc: changed(Disc).then(|| number(Disc)),
            composers: changed(Composer).then(|| list(Composer)),
            bpm: changed(Bpm).then(|| number(Bpm)),
            comment: changed(Comment).then(|| text(Comment)),
            picture,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_edited_fields_are_written() {
        let tags = TrackTags {
            title: Some("Coco".into()),
            artist: Some("Alix Perez".into()),
            year: Some(2019),
            bpm: Some(174.0),
            ..TrackTags::default()
        };
        let previous = MetadataForm::from_tags(&tags);
        assert_eq!(previous.get(MetadataField::Bpm), "174");
        let mut next = previous.clone();
        next.set(MetadataField::Artist, "Alix Perez; Headland ".into());
        next.set(MetadataField::Year, "2020-05".into());
        let changes = next.changes(&previous, None);
        assert_eq!(
            changes.artists,
            Some(vec!["Alix Perez".to_string(), "Headland".to_string()])
        );
        assert_eq!(changes.year, Some(2020));
        assert_eq!(changes.title, None);
        assert!(MetadataForm::from_tags(&tags)
            .changes(&previous, None)
            .is_empty());
    }

    #[test]
    fn saves_only_writable_formats() {
        assert!(can_save("/m/a.FLAC"));
        assert!(!can_save("/m/a.m4a"));
    }
}
