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

pub use collector::{SyncLyricsLine, SyncLyricsTag};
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
    pub replay_gain_album_db: Option<f64>,
    /// ReplayGain peaks as linear sample values (1.0 = full scale).
    pub replay_gain_track_peak: Option<f64>,
    pub replay_gain_album_peak: Option<f64>,
    pub duration: f64,
    /// Container name as music-metadata reports it ("MPEG", "FLAC", "WAVE", "M4A/isom/iso2" …).
    pub container: Option<String>,
    pub sample_rate: Option<u32>,
    /// Bits per sample (e.g. 16, 24, 32, or 1 for DSD) when known.
    pub bits_per_sample: Option<u8>,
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
    channels: Option<u8>,
    bits_per_sample: Option<u8>,
    lossless: Option<bool>,
    codec: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct EmbeddedLyricsData {
    pub text_lyrics: Vec<String>,
    pub sync_lyrics: Vec<SyncLyricsTag>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct InspectedMetadata {
    pub tags: TrackTags,
    pub format: Vec<(String, String)>,
    pub common: Vec<(String, String)>,
    pub native: Vec<(String, String)>,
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
    let mut collector = Collector::new();
    let (tags, _, _) = read_tags_internal(path, include_picture, &mut collector, false)?;
    Ok(tags)
}

/// Reads embedded lyrics (unsynchronized text tags + ID3v2 SYLT) from an audio file without
/// parsing audio frames except where needed for Ogg Vorbis comments.
pub fn read_embedded_lyrics(path: &Path) -> Result<EmbeddedLyricsData, TagReadError> {
    let file = File::open(path).map_err(|error| io_error(&error))?;
    let file_size = file.metadata().map_err(|error| io_error(&error))?.len();
    let mut reader = BufReader::new(file);
    let Some(file_type) = detect_file_type(path, &mut reader).map_err(|error| io_error(&error))?
    else {
        return Ok(EmbeddedLyricsData::default());
    };
    let mut collector = Collector::with_extras(true, false);
    match file_type {
        FileType::Mpeg | FileType::Aac => {
            containers::read_mpeg(&mut reader, file_size, false, &mut collector)?;
        }
        FileType::Flac => {
            containers::read_flac(&mut reader, file_size, false, &mut collector)?;
        }
        FileType::Wav => {
            containers::read_wave(&mut reader, file_size, false, &mut collector)?;
        }
        FileType::Aiff => {
            containers::read_aiff(&mut reader, file_size, false, &mut collector)?;
        }
        FileType::Mp4 => {
            containers::read_mp4(&mut reader, file_size, false, &mut collector)?;
        }
        FileType::Vorbis | FileType::Opus | FileType::Speex => {
            let _ = read_properties(&mut reader, file_type, false, &mut collector);
        }
        _ => {}
    }
    let collected = collector.finish();
    Ok(EmbeddedLyricsData {
        text_lyrics: collected.raw_lyrics,
        sync_lyrics: collected.sync_lyrics,
    })
}

/// Full track metadata for the inspector: editable fields, format info, common map and native tags.
pub fn inspect_track_metadata(path: &Path) -> Result<InspectedMetadata, TagReadError> {
    let mut collector = Collector::with_extras(false, true);
    let (tags, properties, collected) =
        read_tags_internal(path, false, &mut collector, true)?;

    let mut format = Vec::new();
    if let Some(container) = &tags.container {
        format.push(("container".to_string(), container.clone()));
    }
    if let Some(codec) = &properties.codec {
        format.push(("codec".to_string(), codec.clone()));
    }
    if let Some(lossless) = properties.lossless {
        format.push(("lossless".to_string(), lossless.to_string()));
    }
    if let Some(channels) = properties.channels {
        format.push(("numberOfChannels".to_string(), channels.to_string()));
    }
    if let Some(sample_rate) = tags.sample_rate {
        format.push(("sampleRate".to_string(), sample_rate.to_string()));
    }
    if let Some(bits) = properties.bits_per_sample {
        format.push(("bitsPerSample".to_string(), bits.to_string()));
    }
    if let Some(bit_rate) = tags.bit_rate {
        format.push(("bitrate".to_string(), (bit_rate.round() as u64).to_string()));
    }
    if tags.duration > 0.0 && tags.duration.is_finite() {
        format.push(("duration".to_string(), format!("{:.3}", tags.duration)));
    }
    if !collected.tag_types.is_empty() {
        let names: Vec<&str> = collected.tag_types.iter().map(|t| t.name()).collect();
        format.push(("tagTypes".to_string(), names.join(", ")));
    }

    let mut common = Vec::new();
    let mut push_opt = |key: &str, value: Option<String>| {
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            common.push((key.to_string(), value));
        }
    };
    push_opt("title", tags.title.clone());
    push_opt("artist", tags.artist.clone());
    push_opt(
        "artists",
        collected
            .artists
            .as_ref()
            .filter(|a| !a.is_empty())
            .map(|a| a.join(", ")),
    );
    push_opt("albumartist", tags.album_artist.clone());
    push_opt("album", tags.album.clone());
    push_opt("genre", tags.genre.clone());
    push_opt("composer", tags.composer.clone());
    push_opt("year", tags.year.map(|y| y.to_string()));
    push_opt("track", tags.track_number.map(|n| n.to_string()));
    push_opt("disk", tags.disk_number.map(|n| n.to_string()));
    push_opt("bpm", tags.bpm.map(|b| b.to_string()));
    push_opt("comment", tags.comment.clone());
    if let Some(rg) = tags.replay_gain_track_db {
        common.push(("replaygain_track_gain".to_string(), format!("{rg:.2} dB")));
    }
    if let Some(rg) = tags.replay_gain_album_db {
        common.push(("replaygain_album_gain".to_string(), format!("{rg:.2} dB")));
    }

    Ok(InspectedMetadata {
        tags,
        format,
        common,
        native: collected.native_tags,
    })
}

fn read_tags_internal(
    path: &Path,
    include_picture: bool,
    collector: &mut Collector,
    full_properties: bool,
) -> Result<(TrackTags, AudioProperties, collector::Collected), TagReadError> {
    let file = File::open(path).map_err(|error| io_error(&error))?;
    let file_size = file.metadata().map_err(|error| io_error(&error))?.len();
    let mut reader = BufReader::new(file);

    // Handle native DSD containers (`.dsf` / `.dff`) before lofty probing.
    if crate::dsd::is_dsd_extension(path.extension().and_then(|e| e.to_str())) {
        if let Ok(dsd) = crate::dsd::probe_reader(&mut reader) {
            if let Some(id3_offset) = dsd.id3_offset {
                if id3_offset < file_size {
                    let _ = reader.seek(SeekFrom::Start(id3_offset));
                    let _ = id3::read_id3v2(&mut reader, file_size, include_picture, collector);
                }
            }
            let collected = std::mem::take(collector).finish();
            let bit_rate = Some(dsd.dsd_sample_rate as f64 * dsd.channels as f64);
            let label = dsd.rate_label().to_string();
            let properties = AudioProperties {
                duration: dsd.duration,
                sample_rate: Some(dsd.dsd_sample_rate),
                bit_rate,
                channels: Some(dsd.channels.min(255) as u8),
                bits_per_sample: Some(1),
                lossless: Some(true),
                codec: Some(label.clone()),
            };
            let tags = TrackTags {
                title: collected.title.clone(),
                artist: collected.artist.clone(),
                album: collected.album.clone(),
                album_artist: collected.album_artist.clone(),
                genre: collected.genre.clone(),
                composer: collected.composer.clone(),
                comment: collected.comment.clone(),
                disc: collected.disc.clone(),
                track_number: collected.track_number,
                disk_number: collected.disk_number,
                year: collected.year,
                bpm: collected.bpm,
                replay_gain_track_db: collected.replay_gain_track_db,
                replay_gain_album_db: collected.replay_gain_album_db,
                replay_gain_track_peak: collected.replay_gain_track_peak,
                replay_gain_album_peak: collected.replay_gain_album_peak,
                duration: properties.duration,
                container: Some(label),
                sample_rate: properties.sample_rate,
                bits_per_sample: properties.bits_per_sample,
                bit_rate: properties.bit_rate,
                picture: collected.picture.clone(),
            };
            return Ok((tags, properties, collected));
        }
        let _ = reader.seek(SeekFrom::Start(0));
    }

    let Some(file_type) = detect_file_type(path, &mut reader).map_err(|error| io_error(&error))?
    else {
        return Err(TagReadError::Format("Unknown audio format".into()));
    };

    // Set where music-metadata read the duration from the stream itself rather than estimating it.
    let mut stream_properties: Option<AudioProperties> = None;
    let container = match file_type {
        FileType::Mpeg => {
            containers::read_mpeg(&mut reader, file_size, include_picture, collector)?;
            Some("MPEG".to_string())
        }
        FileType::Aac => {
            containers::read_mpeg(&mut reader, file_size, include_picture, collector)?;
            if let Some((sample_rate, frames, bytes)) =
                containers::adts_frames(&mut reader, file_size)?
            {
                let frames_per_second = f64::from(sample_rate) / 1024.0;
                stream_properties = Some(AudioProperties {
                    duration: frames as f64 * 1024.0 / f64::from(sample_rate),
                    sample_rate: Some(sample_rate),
                    bit_rate: Some(8.0 * (bytes as f64 / frames as f64) * frames_per_second + 0.5),
                    channels: None,
                    bits_per_sample: None,
                    lossless: Some(false),
                    codec: Some("AAC".to_string()),
                });
            }
            Some(format!(
                "ADTS/{}",
                adts_version(&mut reader).unwrap_or("MPEG-4")
            ))
        }
        FileType::Flac => {
            let stream =
                containers::read_flac(&mut reader, file_size, include_picture, collector)?;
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
                channels: (stream.channels > 0).then_some(stream.channels),
                bits_per_sample: (stream.bits_per_sample > 0).then_some(stream.bits_per_sample),
                lossless: Some(true),
                codec: Some("FLAC".to_string()),
            });
            Some("FLAC".to_string())
        }
        FileType::Wav => {
            containers::read_wave(&mut reader, file_size, include_picture, collector)?;
            Some("WAVE".to_string())
        }
        FileType::Aiff => {
            containers::read_aiff(&mut reader, file_size, include_picture, collector)?;
            aiff_container(&mut reader)
        }
        FileType::Mp4 => {
            containers::read_mp4(&mut reader, file_size, include_picture, collector)?;
            mp4_container(&mut reader)
        }
        FileType::Vorbis | FileType::Opus | FileType::Speex => Some("Ogg".to_string()),
        _ => None,
    };

    let properties = match stream_properties {
        Some(mut properties) => {
            if full_properties {
                if let Ok(tagged) = read_properties(&mut reader, file_type, false, &mut Collector::new()) {
                    let lofty_props = tagged.properties();
                    properties.channels = lofty_props.channels();
                    properties.bits_per_sample = lofty_props.bit_depth();
                }
            }
            properties
        }
        None => {
            let tagged = read_properties(&mut reader, file_type, include_picture, collector)?;
            let lofty_props = tagged.properties();
            let mut properties = AudioProperties {
                duration: lofty_props.duration().as_secs_f64(),
                sample_rate: lofty_props.sample_rate().filter(|rate| *rate > 0),
                bit_rate: lofty_props
                    .audio_bitrate()
                    .or_else(|| lofty_props.overall_bitrate())
                    .map(|kbps| f64::from(kbps) * 1000.0),
                channels: lofty_props.channels(),
                bits_per_sample: lofty_props.bit_depth(),
                lossless: Some(matches!(
                    file_type,
                    FileType::Flac | FileType::Wav | FileType::Aiff | FileType::WavPack | FileType::Ape
                )),
                codec: Some(codec_label(file_type).to_string()),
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
    let collected = std::mem::take(collector).finish();
    let tags = TrackTags {
        title: collected.title.clone(),
        artist: collected.artist.clone(),
        album: collected.album.clone(),
        album_artist: collected.album_artist.clone(),
        genre: collected.genre.clone(),
        composer: collected.composer.clone(),
        comment: collected.comment.clone(),
        disc: collected.disc.clone(),
        track_number: collected.track_number,
        disk_number: collected.disk_number,
        year: collected.year,
        bpm: collected.bpm,
        replay_gain_track_db: collected.replay_gain_track_db,
        replay_gain_album_db: collected.replay_gain_album_db,
        replay_gain_track_peak: collected.replay_gain_track_peak,
        replay_gain_album_peak: collected.replay_gain_album_peak,
        duration: properties.duration,
        container: container.or_else(|| Some(format!("{file_type:?}"))),
        sample_rate: properties.sample_rate,
        bits_per_sample: properties.bits_per_sample,
        bit_rate: properties.bit_rate,
        picture: collected.picture.clone(),
    };
    Ok((tags, properties, collected))
}

fn codec_label(file_type: FileType) -> &'static str {
    match file_type {
        FileType::Mpeg => "MPEG",
        FileType::Aac => "AAC",
        FileType::Flac => "FLAC",
        FileType::Wav => "PCM",
        FileType::Aiff => "PCM",
        FileType::Mp4 => "MP4/AAC",
        FileType::Vorbis => "Vorbis",
        FileType::Opus => "Opus",
        FileType::Speex => "Speex",
        _ => "Unknown",
    }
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
