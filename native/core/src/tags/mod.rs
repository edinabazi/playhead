//! Reads the tags and audio properties the library needs from one file.
//!
//! The fields mirror what Playhead's Node scanner took from music-metadata, so tracks scanned
//! here look the same as tracks scanned before. Tags are read by our own readers, which follow
//! music-metadata's rules (see `collector`); lofty supplies the duration, sample rate and bitrate.

mod collector;
mod containers;
mod id3;
mod text;
mod write;

pub use write::{write_track_tags, Picture, TagChanges, TagWriteError};

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use lofty::config::{ParseOptions, ParsingMode};
use lofty::file::{AudioFile, FileType, TaggedFile};
use lofty::ogg::tag::VorbisComments;
use lofty::ogg::OggPictureStorage;

use collector::{Collector, TagType, Value};

/// Why a file could not be read.
#[derive(Debug, Clone, PartialEq)]
pub enum TagReadError {
    /// The file could not be opened or read (missing, no permission, drive gone).
    Io { code: String, message: String },
    /// The file was read but is not a valid audio file of a known format.
    Format(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackTags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    /// Every genre, joined with ", ".
    pub genre: Option<String>,
    pub composer: Option<String>,
    /// Every comment's text, joined with ", ".
    pub comment: Option<String>,
    /// The Disc tag as written, or the disc number when there is no such tag.
    pub disc: Option<String>,
    pub track_number: Option<u32>,
    pub disk_number: Option<u32>,
    pub year: Option<i64>,
    pub bpm: Option<f64>,
    pub replay_gain_track_db: Option<f64>,
    pub duration: f64,
    /// Container name as music-metadata reports it ("MPEG", "FLAC", "WAVE", "M4A/isom/iso2" …).
    pub container: Option<String>,
    pub sample_rate: Option<u32>,
    /// Bits per second.
    pub bit_rate: Option<f64>,
    /// The first embedded picture.
    pub picture: Option<Vec<u8>>,
}

struct AudioProperties {
    duration: f64,
    sample_rate: Option<u32>,
    /// Bits per second.
    bit_rate: Option<f64>,
}

pub fn io_error_code(error: &std::io::Error) -> &'static str {
    use std::io::ErrorKind::*;
    match error.kind() {
        NotFound => "ENOENT",
        PermissionDenied => "EACCES",
        IsADirectory => "EISDIR",
        TimedOut => "ETIMEDOUT",
        AlreadyExists => "EEXIST",
        NotADirectory => "ENOTDIR",
        DirectoryNotEmpty => "ENOTEMPTY",
        ReadOnlyFilesystem => "EROFS",
        StorageFull => "ENOSPC",
        InvalidFilename => "ENAMETOOLONG",
        ResourceBusy => "EBUSY",
        _ => "EIO",
    }
}

fn io_error(error: &std::io::Error) -> TagReadError {
    use std::io::ErrorKind::*;
    match error.kind() {
        // Running out of data or seeking before the start means a broken file, not a bad drive.
        UnexpectedEof | InvalidInput | InvalidData => TagReadError::Format(error.to_string()),
        _ => TagReadError::Io {
            code: io_error_code(error).to_string(),
            message: error.to_string(),
        },
    }
}

fn parse_error(error: lofty::error::FileParseError) -> TagReadError {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(&error);
    while let Some(current) = source {
        if let Some(io) = current.downcast_ref::<std::io::Error>() {
            return io_error(io);
        }
        source = current.source();
    }
    TagReadError::Format(error.to_string())
}

pub fn read_track_tags(path: &Path, include_picture: bool) -> Result<TrackTags, TagReadError> {
    let file = File::open(path).map_err(|error| io_error(&error))?;
    let file_size = file.metadata().map_err(|error| io_error(&error))?.len();
    let mut reader = BufReader::new(file);
    let Some(file_type) = detect_file_type(path, &mut reader).map_err(|error| io_error(&error))?
    else {
        return Err(TagReadError::Format("Unknown audio format".into()));
    };

    let mut collector = Collector::new();
    // Set where music-metadata read the duration from the stream itself rather than estimating it.
    let mut stream_properties: Option<AudioProperties> = None;
    let container = match file_type {
        FileType::Mpeg => {
            containers::read_mpeg(&mut reader, file_size, include_picture, &mut collector)?;
            Some("MPEG".to_string())
        }
        FileType::Aac => {
            containers::read_mpeg(&mut reader, file_size, include_picture, &mut collector)?;
            if let Some((sample_rate, frames, bytes)) =
                containers::adts_frames(&mut reader, file_size)?
            {
                let frames_per_second = f64::from(sample_rate) / 1024.0;
                stream_properties = Some(AudioProperties {
                    duration: frames as f64 * 1024.0 / f64::from(sample_rate),
                    sample_rate: Some(sample_rate),
                    bit_rate: Some(8.0 * (bytes as f64 / frames as f64) * frames_per_second + 0.5),
                });
            }
            Some(format!(
                "ADTS/{}",
                adts_version(&mut reader).unwrap_or("MPEG-4")
            ))
        }
        FileType::Flac => {
            let stream =
                containers::read_flac(&mut reader, file_size, include_picture, &mut collector)?;
            let duration = if stream.sample_rate > 0 {
                stream.total_samples as f64 / f64::from(stream.sample_rate)
            } else {
                0.0
            };
            stream_properties = Some(AudioProperties {
                duration,
                sample_rate: (stream.sample_rate > 0).then_some(stream.sample_rate),
                bit_rate: stream
                    .audio_start
                    .filter(|_| duration > 0.0)
                    .map(|start| 8.0 * file_size.saturating_sub(start) as f64 / duration),
            });
            Some("FLAC".to_string())
        }
        FileType::Wav => {
            containers::read_wave(&mut reader, file_size, include_picture, &mut collector)?;
            Some("WAVE".to_string())
        }
        FileType::Aiff => {
            containers::read_aiff(&mut reader, file_size, include_picture, &mut collector)?;
            aiff_container(&mut reader)
        }
        FileType::Mp4 => {
            containers::read_mp4(&mut reader, file_size, include_picture, &mut collector)?;
            mp4_container(&mut reader)
        }
        FileType::Vorbis | FileType::Opus | FileType::Speex => Some("Ogg".to_string()),
        _ => None,
    };

    let properties = match stream_properties {
        Some(properties) => properties,
        None => {
            let tagged = read_properties(&mut reader, file_type, include_picture, &mut collector)?;
            let properties = tagged.properties();
            let mut properties = AudioProperties {
                duration: properties.duration().as_secs_f64(),
                sample_rate: properties.sample_rate().filter(|rate| *rate > 0),
                bit_rate: properties
                    .audio_bitrate()
                    .or_else(|| properties.overall_bitrate())
                    .map(|kbps| f64::from(kbps) * 1000.0),
            };
            if file_type == FileType::Opus && properties.duration > 0.0 {
                if let Some(offset) = containers::opus_data_offset(&mut reader)? {
                    properties.bit_rate =
                        Some(8.0 * file_size.saturating_sub(offset) as f64 / properties.duration);
                }
            }
            properties
        }
    };
    let collected = collector.finish();
    Ok(TrackTags {
        title: collected.title,
        artist: collected.artist,
        album: collected.album,
        album_artist: collected.album_artist,
        genre: collected.genre,
        composer: collected.composer,
        comment: collected.comment,
        disc: collected.disc,
        track_number: collected.track_number,
        disk_number: collected.disk_number,
        year: collected.year,
        bpm: collected.bpm,
        replay_gain_track_db: collected.replay_gain_track_db,
        duration: properties.duration,
        container: container.or_else(|| Some(format!("{file_type:?}"))),
        sample_rate: properties.sample_rate,
        bit_rate: properties.bit_rate,
        picture: collected.picture,
    })
}

/// The audio properties, read by lofty. Lofty is strict by default; a file it rejects gets a
/// second, lenient try, because the Node scanner accepted files with small faults. Ogg files also
/// give their Vorbis comments here, since lofty reassembles the pages they span.
fn read_properties(
    reader: &mut BufReader<File>,
    file_type: FileType,
    include_picture: bool,
    collector: &mut Collector,
) -> Result<TaggedFile, TagReadError> {
    let ogg = matches!(
        file_type,
        FileType::Vorbis | FileType::Opus | FileType::Speex
    );
    let mut first_error = None;
    for mode in [ParsingMode::BestAttempt, ParsingMode::Relaxed] {
        let options = ParseOptions::new()
            .read_properties(true)
            .read_tags(ogg)
            .read_cover_art(ogg && include_picture)
            .implicit_conversions(false)
            .parsing_mode(mode);
        reader
            .seek(SeekFrom::Start(0))
            .map_err(|error| io_error(&error))?;
        let result = match file_type {
            FileType::Vorbis => lofty::ogg::VorbisFile::read_from(reader, options).map(|file| {
                add_ogg_comments(file.vorbis_comments(), include_picture, collector);
                file.into()
            }),
            FileType::Opus => lofty::ogg::OpusFile::read_from(reader, options).map(|file| {
                add_ogg_comments(file.vorbis_comments(), include_picture, collector);
                file.into()
            }),
            FileType::Speex => lofty::ogg::SpeexFile::read_from(reader, options).map(|file| {
                add_ogg_comments(file.vorbis_comments(), include_picture, collector);
                file.into()
            }),
            _ => lofty::probe::Probe::new(&mut *reader)
                .options(options)
                .set_file_type(file_type)
                .read(),
        };
        match result {
            Ok(tagged) => return Ok(tagged),
            Err(error) => {
                let error = parse_error(error);
                if matches!(error, TagReadError::Io { .. }) {
                    return Err(error);
                }
                first_error.get_or_insert(error);
            }
        }
    }
    Err(first_error.unwrap_or_else(|| TagReadError::Format("Unreadable file".into())))
}

fn add_ogg_comments(comments: &VorbisComments, include_picture: bool, collector: &mut Collector) {
    for (key, value) in comments.items() {
        containers::add_vorbis_comment(&format!("{key}={value}"), include_picture, collector);
    }
    if include_picture {
        for (picture, _) in comments.pictures() {
            let format = picture
                .mime_type()
                .map(|mime| mime.as_str().to_string())
                .unwrap_or_default();
            collector.add(
                TagType::Vorbis,
                "METADATA_BLOCK_PICTURE",
                Value::Picture {
                    format,
                    data: picture.data().to_vec(),
                },
            );
        }
    }
}

/// Picks the parser the way music-metadata did: by extension, then by content. Ogg files are
/// checked for the codec they carry, since ".ogg" may hold Opus.
fn detect_file_type(
    path: &Path,
    reader: &mut BufReader<File>,
) -> std::io::Result<Option<FileType>> {
    let mut header = [0u8; 64];
    let read = reader.read(&mut header)?;
    reader.seek(SeekFrom::Start(0))?;
    let header = &header[..read];
    let by_extension = FileType::from_path(path);
    if matches!(
        by_extension,
        Some(FileType::Vorbis | FileType::Opus | FileType::Speex)
    ) && header.starts_with(b"OggS")
    {
        let contains = |needle: &[u8]| header.windows(needle.len()).any(|window| window == needle);
        if contains(b"OpusHead") {
            return Ok(Some(FileType::Opus));
        }
        if contains(b"\x01vorbis") {
            return Ok(Some(FileType::Vorbis));
        }
        if contains(b"Speex   ") {
            return Ok(Some(FileType::Speex));
        }
    }
    if by_extension.is_some() {
        return Ok(by_extension);
    }
    Ok(FileType::from_buffer(header))
}

/// "M4A/isom/iso2": the major brand followed by the compatible brands, without repeats.
fn mp4_container(reader: &mut BufReader<File>) -> Option<String> {
    reader.seek(SeekFrom::Start(0)).ok()?;
    let mut header = [0u8; 8];
    reader.read_exact(&mut header).ok()?;
    if &header[4..8] != b"ftyp" {
        return None;
    }
    let size = u32::from_be_bytes(header[..4].try_into().ok()?) as usize;
    if !(16..=4096).contains(&size) {
        return None;
    }
    let mut body = vec![0u8; size - 8];
    reader.read_exact(&mut body).ok()?;
    let mut brands: Vec<String> = Vec::new();
    let mut push = |bytes: &[u8]| {
        let brand = String::from_utf8_lossy(bytes)
            .trim_end_matches(['\0', ' '])
            .to_string();
        if !brand.is_empty() && !brands.contains(&brand) {
            brands.push(brand);
        }
    };
    push(&body[..4]);
    for chunk in body[8..].as_chunks::<4>().0 {
        push(chunk);
    }
    (!brands.is_empty()).then(|| brands.join("/"))
}

fn aiff_container(reader: &mut BufReader<File>) -> Option<String> {
    reader.seek(SeekFrom::Start(8)).ok()?;
    let mut form = [0u8; 4];
    reader.read_exact(&mut form).ok()?;
    Some(if &form == b"AIFC" { "AIFF-C" } else { "AIFF" }.to_string())
}

/// The MPEG version bit of the first ADTS frame header, after any ID3v2 tag.
fn adts_version(reader: &mut BufReader<File>) -> Option<&'static str> {
    reader.seek(SeekFrom::Start(0)).ok()?;
    let mut buffer = vec![0u8; 64 * 1024];
    let read = reader.read(&mut buffer).ok()?;
    let buffer = &buffer[..read];
    let mut start = 0;
    if buffer.len() >= 10 && &buffer[..3] == b"ID3" {
        let size = buffer[6..10]
            .iter()
            .fold(0usize, |size, byte| (size << 7) | (*byte as usize & 0x7f));
        start = 10 + size;
    }
    let window = buffer.get(start..)?;
    window
        .windows(2)
        .find(|pair| pair[0] == 0xff && pair[1] & 0xf6 == 0xf0)
        .map(|pair| {
            if pair[1] & 0x08 == 0 {
                "MPEG-4"
            } else {
                "MPEG-2"
            }
        })
}
