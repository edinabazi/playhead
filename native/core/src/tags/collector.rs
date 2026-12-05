//! Merges the tags of one file into the fields the library keeps, with the rules music-metadata's
//! `MetadataCollector` used: which tag format wins, which tags may repeat and how numbers are read.
//! Following them closely keeps tracks scanned here identical to tracks scanned by the Node
//! scanner, down to its quirks (a later track number wins whatever its format, for instance).

use std::collections::HashMap;

use super::text::{js_parse_float, js_parse_int, js_trim};

/// The tag formats a file can carry, named as music-metadata names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TagType {
    Ape,
    Vorbis,
    Id3v24,
    Id3v23,
    Id3v22,
    /// RIFF INFO chunks in WAV files.
    Exif,
    /// MP4 `ilst` atoms.
    ITunes,
    Aiff,
    Id3v1,
}

impl TagType {
    /// Human-readable tag format label, matching music-metadata's names.
    pub fn name(self) -> &'static str {
        match self {
            TagType::Ape => "APEv2",
            TagType::Vorbis => "vorbis",
            TagType::Id3v24 => "ID3v2.4",
            TagType::Id3v23 => "ID3v2.3",
            TagType::Id3v22 => "ID3v2.2",
            TagType::Exif => "exif",
            TagType::ITunes => "iTunes",
            TagType::Aiff => "AIFF",
            TagType::Id3v1 => "ID3v1",
        }
    }

    /// Lower wins. The numbers are music-metadata's `TagPriority` positions.
    fn priority(self) -> u32 {
        match self {
            TagType::Ape => 2,
            TagType::Vorbis => 3,
            TagType::Id3v24 => 4,
            TagType::Id3v23 => 5,
            TagType::Id3v22 => 6,
            TagType::Exif => 7,
            TagType::ITunes => 9,
            TagType::Aiff => 10,
            TagType::Id3v1 => 11,
        }
    }

    pub fn id3v2(major: u8) -> Option<TagType> {
        match major {
            2 => Some(TagType::Id3v22),
            3 => Some(TagType::Id3v23),
            4 => Some(TagType::Id3v24),
            _ => None,
        }
    }
}

/// Values filled from other tags rank behind every real tag.
const ARTIFICIAL: u32 = 500;
/// The priority music-metadata assumes for a field no tag has set yet.
const UNSET: u32 = 1000;

#[derive(Debug, Clone, PartialEq)]
pub struct SyncLyricsLine {
    pub text: String,
    pub timestamp: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SyncLyricsTag {
    /// 1 = MPEG frames, 2 = milliseconds (ID3v2 SYLT).
    pub time_stamp_format: u8,
    pub lines: Vec<SyncLyricsLine>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Number(f64),
    Picture { format: String, data: Vec<u8> },
    SyncLyrics(SyncLyricsTag),
}

impl Value {
    /// `String(value)` for text and numbers.
    fn as_text(&self) -> Option<String> {
        match self {
            Value::Text(text) => Some(text.clone()),
            Value::Number(number) => Some(js_number_to_string(*number)),
            Value::Picture { .. } | Value::SyncLyrics(_) => None,
        }
    }
}

fn js_number_to_string(number: f64) -> String {
    if number.is_nan() {
        "NaN".into()
    } else if number.fract() == 0.0 && number.abs() < 1e21 {
        format!("{}", number as i64)
    } else {
        number.to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Field {
    Title,
    Artist,
    Artists,
    AlbumArtist,
    Album,
    Date,
    Year,
    Track,
    Disk,
    Genre,
    Picture,
    Composer,
    Comment,
    Bpm,
    ReplayGainTrackGain,
    ReplayGainAlbumGain,
    ReplayGainTrackPeak,
    ReplayGainAlbumPeak,
    TotalTracks,
    TotalDiscs,
}

/// The native tag ids whose raw value Playhead keeps as the Disc text.
const DISC_TAG_IDS: [&str; 6] = ["TPOS", "TPA", "DISCNUMBER", "DISC", "DISK", "WM/PARTOFSET"];

fn field_for(tag_type: TagType, id: &str) -> Option<Field> {
    use Field::*;
    // These mappers match ids without regard to case; the others compare them as written.
    let case_insensitive = matches!(
        tag_type,
        TagType::Id3v24 | TagType::Id3v23 | TagType::Id3v22 | TagType::Ape | TagType::ITunes
    );
    let upper;
    let id = if case_insensitive {
        upper = id.to_uppercase();
        upper.as_str()
    } else {
        id
    };
    let field = match tag_type {
        TagType::Id3v24 | TagType::Id3v23 => match id {
            "TIT2" => Title,
            "TPE1" => Artist,
            "TXXX:ARTISTS" | "TXXX:DISCOGS_ARTISTS" | "TXXX:DISCOGS_ARTIST_NAME" => Artists,
            "TPE2" | "TXXX:DISCOGS_ALBUM_ARTISTS" => AlbumArtist,
            "TALB" => Album,
            "TDRV" | "TDRC" | "TXXX:DISCOGS_RELEASED" => Date,
            "TPOS" => Disk,
            "TCON" | "TXXX:STYLE" => Genre,
            "APIC" => Picture,
            "TCOM" => Composer,
            "COMM" => Comment,
            "TRCK" => Track,
            "TBPM" => Bpm,
            "TYER" => Year,
            "TXXX:REPLAYGAIN_TRACK_GAIN" => ReplayGainTrackGain,
            "TXXX:REPLAYGAIN_ALBUM_GAIN" => ReplayGainAlbumGain,
            "TXXX:REPLAYGAIN_TRACK_PEAK" => ReplayGainTrackPeak,
            "TXXX:REPLAYGAIN_ALBUM_PEAK" => ReplayGainAlbumPeak,
            _ => return None,
        },
        TagType::Id3v22 => match id {
            "TT2" => Title,
            "TP1" => Artist,
            "TP2" => AlbumArtist,
            "TAL" => Album,
            "TYE" => Year,
            "TRK" => Track,
            "TPA" => Disk,
            "TCO" => Genre,
            "PIC" => Picture,
            "TCM" => Composer,
            "COM" => Comment,
            "TDR" => Date,
            "TBP" => Bpm,
            _ => return None,
        },
        TagType::ITunes => match id {
            "©NAM" => Title,
            "©ART" => Artist,
            "AART" | "----:COM.APPLE.ITUNES:BAND" => AlbumArtist,
            "©ALB" => Album,
            "©DAY" => Date,
            "TRKN" => Track,
            "DISK" => Disk,
            "©GEN" | "GNRE" => Genre,
            "COVR" => Picture,
            "©WRT" => Composer,
            "©CMT" | "©COM" | "----:COM.APPLE.ITUNES:NOTES" => Comment,
            "TMPO" => Bpm,
            "----:COM.APPLE.ITUNES:REPLAYGAIN_TRACK_GAIN" => ReplayGainTrackGain,
            "----:COM.APPLE.ITUNES:REPLAYGAIN_ALBUM_GAIN" => ReplayGainAlbumGain,
            "----:COM.APPLE.ITUNES:REPLAYGAIN_TRACK_PEAK" => ReplayGainTrackPeak,
            "----:COM.APPLE.ITUNES:REPLAYGAIN_ALBUM_PEAK" => ReplayGainAlbumPeak,
            "----:COM.APPLE.ITUNES:ARTISTS" => Artists,
            _ => return None,
        },
        TagType::Vorbis => match id {
            "TITLE" => Title,
            "ARTIST" => Artist,
            "ARTISTS" | "DISCOGS_ARTISTS" | "DISCOGS_ARTIST_NAME" => Artists,
            "ALBUMARTIST" | "ALBUM ARTIST" | "DISCOGS_ALBUM_ARTISTS" => AlbumArtist,
            "ALBUM" => Album,
            "DATE" | "DISCOGS_RELEASED" => Date,
            "TRACKNUMBER" => Track,
            "DISCNUMBER" => Disk,
            "GENRE" | "STYLE" => Genre,
            "METADATA_BLOCK_PICTURE" => Picture,
            "COMPOSER" => Composer,
            "COMMENT" | "DESCRIPTION" => Comment,
            "TRACKTOTAL" | "TOTALTRACKS" => TotalTracks,
            "DISCTOTAL" | "TOTALDISCS" => TotalDiscs,
            "BPM" => Bpm,
            "REPLAYGAIN_TRACK_GAIN" => ReplayGainTrackGain,
            "REPLAYGAIN_ALBUM_GAIN" => ReplayGainAlbumGain,
            "REPLAYGAIN_TRACK_PEAK" => ReplayGainTrackPeak,
            "REPLAYGAIN_ALBUM_PEAK" => ReplayGainAlbumPeak,
            _ => return None,
        },
        TagType::Ape => match id {
            "TITLE" => Title,
            "ARTIST" => Artist,
            "ARTISTS" => Artists,
            "ALBUM ARTIST" => AlbumArtist,
            "ALBUM" => Album,
            "YEAR" | "DATE" => Date,
            "TRACK" => Track,
            "DISC" | "DISCNUMBER" => Disk,
            "GENRE" => Genre,
            "COVER ART (FRONT)" | "COVER ART (BACK)" => Picture,
            "COMPOSER" => Composer,
            "COMMENT" => Comment,
            "BPM" => Bpm,
            "REPLAYGAIN_TRACK_GAIN" => ReplayGainTrackGain,
            "REPLAYGAIN_ALBUM_GAIN" => ReplayGainAlbumGain,
            "REPLAYGAIN_TRACK_PEAK" => ReplayGainTrackPeak,
            "REPLAYGAIN_ALBUM_PEAK" => ReplayGainAlbumPeak,
            _ => return None,
        },
        TagType::Exif => match id {
            "IART" => Artist,
            "ICRD" => Date,
            "INAM" | "TITL" => Title,
            "IPRD" | "IRPD" => Album,
            "ITRK" | "IPRT" => Track,
            "GNRE" | "IGNR" => Genre,
            "YEAR" => Year,
            "COMM" | "ICMT" => Comment,
            _ => return None,
        },
        TagType::Aiff => match id {
            "NAME" => Title,
            "AUTH" => Artist,
            "ANNO" => Comment,
            _ => return None,
        },
        TagType::Id3v1 => match id {
            "title" => Title,
            "artist" => Artist,
            "album" => Album,
            "year" => Year,
            "track" => Track,
            "genre" => Genre,
            "comment" => Comment,
            _ => return None,
        },
    };
    Some(field)
}

/// What the scan keeps from the merged tags.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Collected {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub artists: Option<Vec<String>>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    /// All genres, joined with ", ".
    pub genre: Option<String>,
    pub composer: Option<String>,
    /// Every comment's text, joined with ", " (as the tag editor shows them).
    pub comment: Option<String>,
    pub disc: Option<String>,
    pub track_number: Option<u32>,
    pub disk_number: Option<u32>,
    pub year: Option<i64>,
    pub bpm: Option<f64>,
    pub replay_gain_track_db: Option<f64>,
    pub replay_gain_album_db: Option<f64>,
    /// ReplayGain peaks as linear sample values (1.0 = full scale).
    pub replay_gain_track_peak: Option<f64>,
    pub replay_gain_album_peak: Option<f64>,
    pub picture: Option<Vec<u8>>,
    pub tag_types: Vec<TagType>,
    pub raw_lyrics: Vec<String>,
    pub sync_lyrics: Vec<SyncLyricsTag>,
    pub native_tags: Vec<(String, String)>,
}

#[derive(Default)]
pub struct Collector {
    collect_lyrics: bool,
    collect_raw: bool,
    origin: HashMap<Field, u32>,
    type_order: Vec<TagType>,
    disc_by_type: HashMap<TagType, String>,
    title: Option<String>,
    artist: Option<String>,
    artists: Option<Vec<String>>,
    album_artist: Option<String>,
    album: Option<String>,
    genre: Option<Vec<String>>,
    composer: Option<Vec<String>>,
    comment: Option<Vec<String>>,
    picture: Option<Vec<u8>>,
    track: Option<f64>,
    disk: Option<f64>,
    /// May be NaN, as music-metadata's `parseInt` result could be.
    year: Option<f64>,
    bpm: Option<f64>,
    replay_gain_db: Option<f64>,
    replay_gain_album_db: Option<f64>,
    replay_gain_peak: Option<f64>,
    replay_gain_album_peak: Option<f64>,
    raw_lyrics: Vec<String>,
    sync_lyrics: Vec<SyncLyricsTag>,
    native_tags: Vec<(String, String)>,
}

impl Collector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_extras(collect_lyrics: bool, collect_raw: bool) -> Self {
        Self {
            collect_lyrics,
            collect_raw,
            ..Self::default()
        }
    }

    /// Notes that the file has tags of this format, which fixes where its Disc tag ranks.
    pub fn register(&mut self, tag_type: TagType) {
        if !self.type_order.contains(&tag_type) {
            self.type_order.push(tag_type);
        }
    }

    /// One native tag, in the order the file stores it.
    pub fn add(&mut self, tag_type: TagType, id: &str, value: Value) {
        self.register(tag_type);
        if self.collect_lyrics {
            match &value {
                Value::Text(text) if is_lyrics_tag_id(id) => {
                    self.raw_lyrics.push(text.clone());
                }
                Value::SyncLyrics(sync) => {
                    self.sync_lyrics.push(sync.clone());
                }
                _ => {}
            }
        }
        if self.collect_raw && !is_artwork_key(id) {
            match &value {
                Value::Text(text) if !text.is_empty() => {
                    self.native_tags.push((id.to_string(), text.clone()));
                }
                Value::Number(number) if number.is_finite() => {
                    self.native_tags
                        .push((id.to_string(), js_number_to_string(*number)));
                }
                Value::SyncLyrics(sync) => {
                    let joined: Vec<&str> = sync
                        .lines
                        .iter()
                        .map(|line| line.text.trim())
                        .filter(|text| !text.is_empty())
                        .collect();
                    if !joined.is_empty() {
                        self.native_tags.push((id.to_string(), joined.join("\n")));
                    }
                }
                _ => {}
            }
        }
        if !self.disc_by_type.contains_key(&tag_type)
            && DISC_TAG_IDS.contains(&id.to_uppercase().as_str())
        {
            if let Some(text) = value.as_text() {
                let text = js_trim(&text).to_string();
                if !text.is_empty() {
                    self.disc_by_type.insert(tag_type, text);
                }
            }
        }
        if let Some(field) = field_for(tag_type, id) {
            self.post_map(tag_type.priority(), field, value);
        }
    }

    fn origin_of(&self, field: Field) -> u32 {
        self.origin.get(&field).copied().unwrap_or(UNSET)
    }

    fn post_map(&mut self, priority: u32, field: Field, value: Value) {
        match field {
            Field::Artist => {
                if let Some(text) = value.as_text() {
                    self.singular_artist(priority, text);
                }
            }
            Field::AlbumArtist => {
                // Values after the first from the same format would fill the plural field only.
                if self.origin.get(&Field::AlbumArtist) == Some(&priority) {
                    return;
                }
                if let Some(text) = value.as_text() {
                    if self.can_set(Field::AlbumArtist, priority) {
                        self.album_artist = Some(text);
                    }
                }
            }
            Field::Artists => {
                if let Some(text) = value.as_text() {
                    self.plural_artist(priority, text);
                }
            }
            Field::Picture => {
                if let Value::Picture { format, data } = value {
                    if fixed_picture_format(&format, &data).is_some() {
                        self.add_picture(priority, data);
                    }
                }
            }
            // Only the track and disc totals; the library does not keep them.
            Field::TotalTracks | Field::TotalDiscs => {}
            Field::Track | Field::Disk => {
                // Not ranked: the last track or disc tag read wins, whatever its format.
                let Some(text) = value.as_text() else { return };
                let first = text.split('/').next().unwrap_or("");
                let number = js_parse_int(first);
                let number = (number.is_finite() && number != 0.0).then_some(number);
                if field == Field::Track {
                    self.track = number;
                } else {
                    self.disk = number;
                }
            }
            Field::Bpm | Field::Year => {
                let Some(text) = value.as_text() else { return };
                let number = js_parse_int(&text);
                if self.can_set(field, priority) {
                    if field == Field::Bpm {
                        self.bpm = Some(number);
                    } else {
                        self.year = Some(number);
                    }
                }
            }
            Field::Date => {
                let Some(text) = value.as_text() else { return };
                let first_four: String = text.chars().take(4).collect();
                let year = js_parse_int(&first_four);
                if !year.is_nan() {
                    self.year = Some(year);
                }
            }
            Field::ReplayGainTrackGain | Field::ReplayGainAlbumGain => {
                // A number here made music-metadata throw; such files never reach this point.
                let Value::Text(text) = value else { return };
                let db = to_db(&text);
                if self.can_set(field, priority) {
                    if field == Field::ReplayGainTrackGain {
                        self.replay_gain_db = Some(db);
                    } else {
                        self.replay_gain_album_db = Some(db);
                    }
                }
            }
            Field::ReplayGainTrackPeak | Field::ReplayGainAlbumPeak => {
                let Some(text) = value.as_text() else { return };
                let peak = js_parse_float(js_trim(&text));
                if peak.is_finite() && peak > 0.0 && self.can_set(field, priority) {
                    if field == Field::ReplayGainTrackPeak {
                        self.replay_gain_peak = Some(peak);
                    } else {
                        self.replay_gain_album_peak = Some(peak);
                    }
                }
            }
            Field::Title | Field::Album => {
                let Some(text) = value.as_text() else { return };
                if self.can_set(field, priority) {
                    if field == Field::Title {
                        self.title = Some(text);
                    } else {
                        self.album = Some(text);
                    }
                }
            }
            Field::Genre | Field::Composer => {
                let Some(text) = value.as_text() else { return };
                let current = self.origin_of(field);
                let list = if field == Field::Genre {
                    &mut self.genre
                } else {
                    &mut self.composer
                };
                if priority == current {
                    let list = list.get_or_insert_with(Vec::new);
                    if !list.contains(&text) {
                        list.push(text);
                    }
                } else if priority < current {
                    *list = Some(vec![text]);
                    self.origin.insert(field, priority);
                }
            }
            Field::Comment => {
                // Unlike genres, repeated comments are all kept.
                let Some(text) = value.as_text() else { return };
                let current = self.origin_of(field);
                if priority == current {
                    self.comment.get_or_insert_with(Vec::new).push(text);
                } else if priority < current {
                    self.comment = Some(vec![text]);
                    self.origin.insert(field, priority);
                }
            }
        }
    }

    /// Singleton fields take a value from a format ranked the same or higher.
    fn can_set(&mut self, field: Field, priority: u32) -> bool {
        if priority <= self.origin_of(field) {
            self.origin.insert(field, priority);
            true
        } else {
            false
        }
    }

    fn singular_artist(&mut self, priority: u32, value: String) {
        if self.origin.get(&Field::Artist) == Some(&priority) {
            // Another value from the same format: it only extends the artists list.
            self.plural_artist(ARTIFICIAL, value);
            return;
        }
        if self.artists.is_none() {
            self.add_artists(ARTIFICIAL, value.clone());
        }
        if self.can_set(Field::Artist, priority) {
            self.artist = Some(value);
        }
    }

    fn plural_artist(&mut self, priority: u32, value: String) {
        let artist_missing = self.artist.as_deref().is_none_or(str::is_empty)
            || self.origin.get(&Field::Artist) == Some(&ARTIFICIAL);
        if artist_missing
            && self
                .artists
                .as_ref()
                .is_none_or(|artists| !artists.contains(&value))
        {
            let mut values = self.artists.clone().unwrap_or_default();
            values.push(value.clone());
            let joined = join_artists(&values);
            if self.can_set(Field::Artist, ARTIFICIAL) {
                self.artist = Some(joined);
            }
        }
        self.add_artists(priority, value);
    }

    fn add_artists(&mut self, priority: u32, value: String) {
        let current = self.origin_of(Field::Artists);
        if priority == current {
            let artists = self.artists.get_or_insert_with(Vec::new);
            if !artists.contains(&value) {
                artists.push(value);
            }
        } else if priority < current {
            self.artists = Some(vec![value]);
            self.origin.insert(Field::Artists, priority);
        }
    }

    fn add_picture(&mut self, priority: u32, data: Vec<u8>) {
        // Only the first picture is used, so equal-ranked later pictures are not kept.
        let current = self.origin_of(Field::Picture);
        if priority < current {
            self.picture = Some(data);
            self.origin.insert(Field::Picture, priority);
        } else if priority == current && self.picture.is_none() {
            self.picture = Some(data);
        }
    }

    pub fn finish(self) -> Collected {
        let disc = self
            .type_order
            .iter()
            .find_map(|tag_type| self.disc_by_type.get(tag_type).cloned())
            .or_else(|| self.disk.map(js_number_to_string));
        let positive = |number: Option<f64>| {
            number
                .filter(|number| number.is_finite() && *number >= 1.0 && *number <= u32::MAX as f64)
                .map(|number| number as u32)
        };
        Collected {
            title: self.title,
            artist: self.artist,
            artists: self.artists,
            album: self.album,
            album_artist: self.album_artist,
            genre: self.genre.map(|genres| genres.join(", ")),
            composer: self.composer.map(|composers| composers.join(", ")),
            comment: self.comment.and_then(|comments| {
                let texts: Vec<String> = comments
                    .into_iter()
                    .filter(|text| !text.is_empty())
                    .collect();
                (!texts.is_empty()).then(|| texts.join(", "))
            }),
            disc,
            track_number: positive(self.track),
            disk_number: positive(self.disk),
            year: self
                .year
                .filter(|year| year.is_finite())
                .map(|year| year as i64),
            bpm: self.bpm.filter(|bpm| bpm.is_finite()),
            replay_gain_track_db: self.replay_gain_db.filter(|db| db.is_finite()),
            replay_gain_album_db: self.replay_gain_album_db.filter(|db| db.is_finite()),
            replay_gain_track_peak: self.replay_gain_peak,
            replay_gain_album_peak: self.replay_gain_album_peak,
            picture: self.picture,
            tag_types: self.type_order,
            raw_lyrics: self.raw_lyrics,
            sync_lyrics: self.sync_lyrics,
            native_tags: self.native_tags,
        }
    }
}

fn is_lyrics_tag_id(id: &str) -> bool {
    id.eq_ignore_ascii_case("USLT")
        || id.eq_ignore_ascii_case("ULT")
        || id.eq_ignore_ascii_case("LYRICS")
        || id.eq_ignore_ascii_case("UNSYNCEDLYRICS")
        || id.eq_ignore_ascii_case("©lyr")
        || id == "©LYR"
}

fn is_artwork_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower == "picture"
        || lower.contains("picture")
        || lower.contains("artwork")
        || lower.contains("cover")
        || lower == "apic"
        || lower == "pic"
        || lower == "covr"
}

fn join_artists(artists: &[String]) -> String {
    if artists.len() > 2 {
        format!(
            "{} & {}",
            artists[..artists.len() - 1].join(", "),
            artists[artists.len() - 1]
        )
    } else {
        artists.join(" & ")
    }
}

/// music-metadata's `toRatio(value).dB`: "-7.5 dB" is read as decibels, anything else as a ratio.
fn to_db(value: &str) -> f64 {
    let parts: Vec<String> = value
        .split(' ')
        .map(|part| js_trim(part).to_lowercase())
        .collect();
    let number = js_parse_float(&parts[0]);
    if parts.len() == 2 && parts[1] == "db" {
        number
    } else {
        10.0 * number.log10()
    }
}

/// The checks of music-metadata's `postFixPicture`: pictures without data are dropped, and so are
/// pictures without a type whose bytes are not a known image.
fn fixed_picture_format(format: &str, data: &[u8]) -> Option<String> {
    if data.is_empty() {
        return None;
    }
    if format.is_empty() {
        return sniff_image(data).map(str::to_string);
    }
    Some(format.to_lowercase())
}

fn sniff_image(data: &[u8]) -> Option<&'static str> {
    let starts = |magic: &[u8]| data.starts_with(magic);
    if starts(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if starts(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if starts(b"GIF8") {
        Some("image/gif")
    } else if starts(b"BM") {
        Some("image/bmp")
    } else if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some("image/webp")
    } else if starts(b"II*\0") || starts(b"MM\0*") {
        Some("image/tiff")
    } else if starts(&[0, 0, 1, 0]) {
        Some("image/x-icon")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> Value {
        Value::Text(value.to_string())
    }

    #[test]
    fn the_first_artist_of_a_tag_wins_and_higher_ranked_formats_replace_it() {
        let mut collector = Collector::new();
        collector.add(TagType::Id3v23, "TPE1", text("One"));
        collector.add(TagType::Id3v23, "TPE1", text("Two"));
        collector.add(TagType::Id3v1, "artist", text("Old"));
        assert_eq!(collector.finish().artist.as_deref(), Some("One"));

        let mut collector = Collector::new();
        collector.add(TagType::Id3v23, "TPE1", text("Id3"));
        collector.add(TagType::Ape, "Artist", text("Ape"));
        assert_eq!(collector.finish().artist.as_deref(), Some("Ape"));
    }

    #[test]
    fn comments_keep_repeats_from_the_highest_ranked_format_only() {
        let mut collector = Collector::new();
        collector.add(TagType::Id3v1, "comment", text("Old"));
        collector.add(TagType::Id3v23, "COMM", text("Note"));
        collector.add(TagType::Id3v23, "COMM:iTunNORM", text(" 000003CE"));
        collector.add(TagType::Id3v23, "COMM", text(""));
        collector.add(TagType::Id3v23, "COMM", text("Note"));
        assert_eq!(collector.finish().comment.as_deref(), Some("Note, Note"));
    }

    #[test]
    fn plural_artists_fill_a_missing_artist() {
        let mut collector = Collector::new();
        collector.add(TagType::Vorbis, "ARTISTS", text("A"));
        collector.add(TagType::Vorbis, "ARTISTS", text("B"));
        collector.add(TagType::Vorbis, "ARTISTS", text("C"));
        assert_eq!(collector.finish().artist.as_deref(), Some("A, B & C"));
    }

    #[test]
    fn genres_collect_unique_values_and_the_last_title_wins() {
        let mut collector = Collector::new();
        collector.add(TagType::Vorbis, "GENRE", text("Dubstep"));
        collector.add(TagType::Vorbis, "GENRE", text("Garage"));
        collector.add(TagType::Vorbis, "GENRE", text("Dubstep"));
        collector.add(TagType::Vorbis, "TITLE", text("First"));
        collector.add(TagType::Vorbis, "TITLE", text("Second"));
        let collected = collector.finish();
        assert_eq!(collected.genre.as_deref(), Some("Dubstep, Garage"));
        assert_eq!(collected.title.as_deref(), Some("Second"));
    }

    #[test]
    fn numbers_are_read_like_parse_int() {
        let mut collector = Collector::new();
        collector.add(TagType::Id3v24, "TRCK", text("03/12"));
        collector.add(TagType::Id3v24, "TPOS", text("1/2"));
        collector.add(TagType::Id3v24, "TDRC", text("2019-04-01"));
        collector.add(TagType::Id3v24, "TBPM", text("174.5"));
        collector.add(
            TagType::Id3v24,
            "TXXX:REPLAYGAIN_TRACK_GAIN",
            text("-7.25 dB"),
        );
        let collected = collector.finish();
        assert_eq!(collected.track_number, Some(3));
        assert_eq!(collected.disk_number, Some(1));
        assert_eq!(collected.disc.as_deref(), Some("1/2"));
        assert_eq!(collected.year, Some(2019));
        assert_eq!(collected.bpm, Some(174.0));
        assert_eq!(collected.replay_gain_track_db, Some(-7.25));
    }

    #[test]
    fn a_ratio_replay_gain_and_a_bad_value_are_converted_the_same_way() {
        assert!((to_db("0.5") - (-3.0103)).abs() < 1e-3);
        assert!(to_db("-7.25dB").is_nan());
    }
}
