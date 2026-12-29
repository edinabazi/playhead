//! Writes the fields Playhead's tag editor changed, and only those.
//!
//! Every tag Playhead reads from the file is kept consistent, so the edit reads back the same
//! whichever tag wins: all ID3v2 tags plus ID3v1 and APE in MP3 and FLAC files, Vorbis comments
//! in FLAC files, and the "id3 " chunk and RIFF INFO list in WAV files. Frames, comments, chunks
//! and fields that were not edited are copied byte for byte, so data we do not understand
//! survives.
//!
//! The audio is never moved in place. When the new tags fit where the old ones were, only the tag
//! bytes are overwritten; otherwise the file is rebuilt in a temporary file next to it and renamed
//! over the original.

mod ape;
mod flac;
mod id3v1;
mod id3v2;
mod mpeg;
mod riff;

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// A front cover to embed in place of every picture the file has.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub mime_type: String,
    pub data: Vec<u8>,
}

/// The edited fields. `None` leaves a field as it is; an empty text, an empty list or zero
/// removes it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TagChanges {
    pub title: Option<String>,
    pub artists: Option<Vec<String>>,
    pub album: Option<String>,
    pub album_artists: Option<Vec<String>>,
    pub genres: Option<Vec<String>>,
    pub year: Option<u32>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub composers: Option<Vec<String>>,
    pub bpm: Option<u32>,
    pub comment: Option<String>,
    pub picture: Option<Picture>,
}

impl TagChanges {
    pub fn is_empty(&self) -> bool {
        *self == TagChanges::default()
    }

    /// Whether the edit sets any value, as opposed to only removing some.
    fn sets_anything(&self) -> bool {
        let text = |value: &Option<String>| value.as_deref().is_some_and(|value| !value.is_empty());
        let list =
            |value: &Option<Vec<String>>| value.as_ref().is_some_and(|value| !value.is_empty());
        let number = |value: Option<u32>| value.is_some_and(|value| value > 0);
        text(&self.title)
            || list(&self.artists)
            || text(&self.album)
            || list(&self.album_artists)
            || list(&self.genres)
            || number(self.year)
            || number(self.track)
            || number(self.disc)
            || list(&self.composers)
            || number(self.bpm)
            || text(&self.comment)
            || self.picture.is_some()
    }
}

#[derive(Debug)]
pub enum TagWriteError {
    Io(io::Error),
    /// The file is not one we can safely write tags to.
    Unsupported(String),
}

impl TagWriteError {
    /// An errno name for I/O failures, "EUNSUPPORTED" otherwise.
    pub fn code(&self) -> &'static str {
        match self {
            TagWriteError::Io(error) => super::io_error_code(error),
            TagWriteError::Unsupported(_) => "EUNSUPPORTED",
        }
    }
}

impl std::fmt::Display for TagWriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TagWriteError::Io(error) => write!(f, "{error}"),
            TagWriteError::Unsupported(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for TagWriteError {}

impl From<io::Error> for TagWriteError {
    fn from(error: io::Error) -> Self {
        TagWriteError::Io(error)
    }
}

fn unsupported(message: impl Into<String>) -> TagWriteError {
    TagWriteError::Unsupported(message.into())
}

/// Writes the changes to an MP3, FLAC or WAV file.
pub fn write_track_tags(path: &Path, changes: &TagChanges) -> Result<(), TagWriteError> {
    if changes.is_empty() {
        return Ok(());
    }
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let segments = match extension.as_str() {
        "mp3" => mpeg::plan(&mut file, length, changes)?,
        "flac" => flac::plan(&mut file, length, changes)?,
        "wav" => riff::plan(&mut file, length, changes)?,
        _ => {
            return Err(unsupported(
                "Saving is currently supported for MP3, FLAC, and WAV files.",
            ))
        }
    };
    drop(file);
    apply(path, length, &segments)?;
    Ok(())
}

/// A piece of the new file: bytes of the original file, or new bytes.
#[derive(Debug, Clone, PartialEq)]
enum Segment {
    Copy { from: u64, length: u64 },
    Bytes(Vec<u8>),
}

/// How the new file can be written over the old one without moving any original bytes: the new
/// byte segments that overwrite parts of the file, and where to cut it and add the rest.
struct InPlace<'a> {
    overwrites: Vec<(u64, &'a [u8])>,
    truncate_at: u64,
    tail: Vec<&'a [u8]>,
}

fn in_place(segments: &[Segment]) -> Option<InPlace<'_>> {
    // From the first segment after which only new bytes follow, everything can be appended.
    let tail_start = segments
        .iter()
        .rposition(|segment| matches!(segment, Segment::Copy { .. }))
        .map_or(0, |index| index + 1);
    let mut position = 0;
    let mut overwrites = Vec::new();
    for segment in &segments[..tail_start] {
        match segment {
            Segment::Copy { from, length } => {
                if *from != position {
                    return None;
                }
                position += length;
            }
            Segment::Bytes(bytes) => {
                overwrites.push((position, bytes.as_slice()));
                position += bytes.len() as u64;
            }
        }
    }
    let tail = segments[tail_start..]
        .iter()
        .map(|segment| match segment {
            Segment::Bytes(bytes) => bytes.as_slice(),
            Segment::Copy { .. } => unreachable!(),
        })
        .collect();
    Some(InPlace {
        overwrites,
        truncate_at: position,
        tail,
    })
}

fn apply(path: &Path, original_length: u64, segments: &[Segment]) -> io::Result<()> {
    if let Some(plan) = in_place(segments) {
        // Only the overwritten parts must not reach past the cut, or they would be lost.
        if plan.truncate_at <= original_length {
            let mut file = OpenOptions::new().write(true).open(path)?;
            for (offset, bytes) in &plan.overwrites {
                file.seek(SeekFrom::Start(*offset))?;
                file.write_all(bytes)?;
            }
            let new_length = plan.truncate_at
                + plan
                    .tail
                    .iter()
                    .map(|bytes| bytes.len() as u64)
                    .sum::<u64>();
            if new_length != original_length || !plan.tail.is_empty() {
                file.set_len(plan.truncate_at)?;
                file.seek(SeekFrom::Start(plan.truncate_at))?;
                for bytes in &plan.tail {
                    file.write_all(bytes)?;
                }
            }
            file.sync_all()?;
            return Ok(());
        }
    }
    rewrite(path, segments)
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A short name, not derived from the file's own, so a name near the length limit still works.
fn temp_path(path: &Path) -> PathBuf {
    path.with_file_name(format!(
        ".playhead-{}-{}.tmp",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Builds the new file next to the old one and renames it over it, so a failure at any point
/// leaves the original untouched.
fn rewrite(path: &Path, segments: &[Segment]) -> io::Result<()> {
    let temp = temp_path(path);
    let result = (|| {
        let mut source = File::open(path)?;
        let metadata = source.metadata()?;
        let permissions = metadata.permissions();
        let mut output = BufWriter::with_capacity(1 << 20, File::create(&temp)?);
        for segment in segments {
            match segment {
                Segment::Bytes(bytes) => output.write_all(bytes)?,
                Segment::Copy { from, length } => {
                    source.seek(SeekFrom::Start(*from))?;
                    let copied = io::copy(&mut (&mut source).take(*length), &mut output)?;
                    if copied != *length {
                        return Err(io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            "The file changed while its tags were being saved.",
                        ));
                    }
                }
            }
        }
        let output = output.into_inner().map_err(|error| error.into_error())?;
        keep_created(&output, &metadata);
        output.sync_all()?;
        drop(output);
        fs::set_permissions(&temp, permissions)?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// The new file takes the old one's creation date, where the system lets it be set.
fn keep_created(file: &File, original: &fs::Metadata) {
    #[cfg(target_os = "macos")]
    use std::os::macos::fs::FileTimesExt;
    #[cfg(windows)]
    use std::os::windows::fs::FileTimesExt;
    #[cfg(any(target_os = "macos", windows))]
    if let Ok(created) = original.created() {
        let _ = file.set_times(fs::FileTimes::new().set_created(created));
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = (file, original);
}

fn read_exact_at(file: &mut File, offset: u64, length: usize) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; length];
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Text that fits in Latin-1, the most widely read encoding, or `None`.
fn latin1(text: &str) -> Option<Vec<u8>> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).ok())
        .collect()
}

/// Latin-1 with characters it cannot hold replaced by "?", for fields with no other encoding.
fn latin1_lossy(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect()
}

/// "5", or "5/12" when the old value carried a total.
fn number_keeping_total(number: u32, old: Option<&str>) -> String {
    let total = old
        .and_then(|old| old.split_once('/'))
        .map(|(_, total)| total.trim())
        .filter(|total| !total.is_empty() && total.bytes().all(|byte| byte.is_ascii_digit()));
    match total {
        Some(total) => format!("{number}/{total}"),
        None => number.to_string(),
    }
}

/// Where the tags at the end of an MP3 or FLAC file are: an APEv2 tag, a Lyrics3v2 block and
/// an ID3v1 tag, found the way the reader looks for them.
#[derive(Debug, Default)]
struct Trailing {
    /// Where the audio ends and the trailing tags start.
    start: u64,
    ape: Option<(u64, u64)>,
    lyrics: Option<(u64, u64)>,
    id3v1: Option<u64>,
}

fn find_trailing(file: &mut File, audio_start: u64, length: u64) -> io::Result<Trailing> {
    let mut end = length;
    let mut trailing = Trailing::default();
    if end >= audio_start + 128 && read_exact_at(file, end - 128, 3)? == b"TAG" {
        end -= 128;
        trailing.id3v1 = Some(end);
    }
    if end >= audio_start + 15 {
        let marker = read_exact_at(file, end - 15, 15)?;
        if &marker[6..] == b"LYRICS200" {
            let size = std::str::from_utf8(&marker[..6])
                .ok()
                .and_then(|size| size.parse::<u64>().ok());
            if let Some(size) = size.filter(|size| end >= audio_start + 15 + size) {
                let start = end - 15 - size;
                if read_exact_at(file, start, 11)? == b"LYRICSBEGIN" {
                    trailing.lyrics = Some((start, end));
                    end = start;
                }
            }
        }
    }
    if end >= audio_start + 32 {
        let footer = read_exact_at(file, end - 32, 32)?;
        if &footer[..8] == b"APETAGEX" {
            let size = u64::from(u32::from_le_bytes(footer[12..16].try_into().unwrap()));
            let flags = u32::from_le_bytes(footer[20..24].try_into().unwrap());
            let header = if flags & 0x8000_0000 != 0 { 32 } else { 0 };
            if size >= 32 && end >= audio_start + size + header {
                let start = end - size - header;
                trailing.ape = Some((start, end));
                end = start;
            }
        }
    }
    trailing.start = end;
    Ok(trailing)
}

/// The edited trailing tags, in file order, as one block of new bytes.
fn rewrite_trailing(
    file: &mut File,
    trailing: &Trailing,
    length: u64,
    changes: &TagChanges,
) -> Result<Vec<u8>, TagWriteError> {
    let mut bytes = Vec::new();
    if let Some((start, end)) = trailing.ape {
        let raw = read_exact_at(file, start, (end - start) as usize)?;
        match ape::Ape::parse(&raw) {
            Some(mut tag) => {
                tag.apply(changes);
                bytes.extend(tag.render());
            }
            None => return Err(unsupported("The file's APE tag could not be read.")),
        }
    }
    if let Some((start, end)) = trailing.lyrics {
        bytes.extend(read_exact_at(file, start, (end - start) as usize)?);
    }
    if let Some(start) = trailing.id3v1 {
        let mut tag: [u8; 128] = read_exact_at(file, start, 128)?.try_into().unwrap();
        id3v1::apply(&mut tag, changes);
        bytes.extend(tag);
    }
    debug_assert!(trailing
        .id3v1
        .map_or(trailing.start <= length, |start| start + 128 == length));
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_totals_only_when_they_are_numbers() {
        assert_eq!(number_keeping_total(5, Some("3/12")), "5/12");
        assert_eq!(number_keeping_total(5, Some("3")), "5");
        assert_eq!(number_keeping_total(5, Some("Happy")), "5");
        assert_eq!(number_keeping_total(5, Some("3/x")), "5");
        assert_eq!(number_keeping_total(5, None), "5");
    }

    #[test]
    fn writes_in_place_only_without_moving_original_bytes() {
        let segments = vec![
            Segment::Bytes(vec![1; 10]),
            Segment::Copy {
                from: 10,
                length: 90,
            },
            Segment::Bytes(vec![2; 5]),
        ];
        let plan = in_place(&segments).unwrap();
        assert_eq!(plan.overwrites.len(), 1);
        assert_eq!(plan.truncate_at, 100);
        assert_eq!(plan.tail.len(), 1);
        let moved = vec![
            Segment::Bytes(vec![1; 11]),
            Segment::Copy {
                from: 10,
                length: 90,
            },
        ];
        assert!(in_place(&moved).is_none());
    }

    /// Linux has no way to set the date a file was created.
    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn a_rewritten_file_keeps_the_date_it_was_created() {
        #[cfg(target_os = "macos")]
        use std::os::macos::fs::FileTimesExt;
        #[cfg(windows)]
        use std::os::windows::fs::FileTimesExt;
        use std::time::{Duration, UNIX_EPOCH};

        let path =
            std::env::temp_dir().join(format!("playhead-created-{}.mp3", std::process::id()));
        fs::write(&path, [7; 100]).unwrap();
        let created = UNIX_EPOCH + Duration::from_secs(1_500_000_000);
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_created(created))
            .unwrap();
        let segments = [
            Segment::Bytes(vec![1; 20]),
            Segment::Copy {
                from: 0,
                length: 100,
            },
        ];
        rewrite(&path, &segments).unwrap();
        let metadata = fs::metadata(&path).unwrap();
        assert_eq!(metadata.len(), 120);
        assert_eq!(metadata.created().unwrap(), created);
        assert!(metadata.modified().unwrap() > created + Duration::from_secs(1));
        fs::remove_file(&path).unwrap();
    }
}
