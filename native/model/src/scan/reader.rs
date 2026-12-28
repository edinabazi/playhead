use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use playhead_core::scan::{file_changed_ms, file_created_ms, FolderWalker, FoundFile, WalkError};
use playhead_core::tags::{read_track_tags, TagReadError, TrackTags};
use thiserror::Error;

use super::{folder_art, ScanOptions, METADATA_VERSION};
use crate::ids::{artwork_src, clean_title, make_id};
use crate::records::{LibraryArtwork, LibraryFolder, LibraryTrack};

const WALK_BATCH: usize = 2_000;
const READ_BATCH: usize = 128;
/// Unreadable files of these types still got a format from the old scanner.
const FORMAT_KEPT_ON_FAILURE: [&str; 5] = ["aac", "mp3", "ogg", "opus", "wav"];

#[derive(Debug, Error)]
pub enum ScanError {
    #[error("Selected path is not a folder.")]
    NotAFolder,
    #[error("{0}")]
    Walk(String),
    #[error("The scan was cancelled.")]
    Cancelled,
    #[error("{message}")]
    Read { code: String, message: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanPhase {
    Discovering,
    Reading,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanProgress {
    pub phase: ScanPhase,
    pub discovered: usize,
    pub processed: usize,
    pub directories: u64,
}

pub struct ScannedFolder {
    pub folder: LibraryFolder,
    pub tracks: Vec<LibraryTrack>,
}

/// Which files must be re-read from disk even when their size and timestamps match.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ForceReread {
    /// Only re-read files whose size, timestamps, or scanner version changed.
    #[default]
    None,
    /// Re-read specific paths reported as changed by the filesystem watcher (catches external
    /// taggers that preserve `mtime` and fit edits inside existing ID3v2 padding).
    Paths(HashSet<String>),
    /// Re-read every file in the folder (explicit "Rebuild library index").
    All,
}

impl ForceReread {
    fn includes(&self, path: &str) -> bool {
        match self {
            Self::None => false,
            Self::All => true,
            Self::Paths(paths) => paths.contains(path),
        }
    }
}

fn is_same_file(existing: &LibraryTrack, file: &FoundFile) -> bool {
    existing.path == file.path
        && existing.file_size == Some(file.size as f64)
        && existing.file_modified_at.unwrap_or(0.0).trunc() == file.modified_ms.trunc()
        && match (existing.file_changed_at, file.changed_ms) {
            (Some(prev), Some(curr)) => prev.trunc() == curr.trunc(),
            _ => true,
        }
}

fn is_unchanged(existing: &LibraryTrack, file: &FoundFile) -> bool {
    existing.metadata_version == Some(METADATA_VERSION) && is_same_file(existing, file)
}

fn extension(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn track_from_tags(
    file: &FoundFile,
    tags: Result<(TrackTags, Option<String>), TagReadError>,
    folder_id: &str,
    stored_artwork: Option<LibraryArtwork>,
    existing: Option<&LibraryTrack>,
) -> Result<LibraryTrack, ScanError> {
    let mut track = LibraryTrack {
        id: make_id(&file.path),
        path: file.path.clone(),
        file_name: file_name(&file.path),
        file_size: Some(file.size as f64),
        file_modified_at: Some(file.modified_ms),
        file_created_at: file.created_ms,
        file_changed_at: file.changed_ms,
        metadata_version: Some(METADATA_VERSION),
        folder_id: folder_id.to_string(),
        ..Default::default()
    };
    let ext = extension(&file.path);
    let (tags, cover) = match tags {
        Ok(found) => found,
        Err(error) => {
            if let Some(existing) = existing {
                return Ok(LibraryTrack {
                    folder_id: folder_id.to_string(),
                    file_created_at: file.created_ms,
                    ..existing.clone()
                });
            }
            if let TagReadError::Io { code, message } = error {
                return Err(ScanError::Read { code, message });
            }
            track.title = clean_title(&file.path);
            track.artist = "Unknown Artist".into();
            if FORMAT_KEPT_ON_FAILURE.contains(&ext.to_lowercase().as_str()) {
                track.audio_format = Some(ext.to_uppercase());
            }
            return Ok(track);
        }
    };
    let non_empty = |value: Option<String>| value.filter(|v| !v.is_empty());
    track.title = non_empty(tags.title).unwrap_or_else(|| clean_title(&file.path));
    track.artist = non_empty(tags.artist).unwrap_or_else(|| "Unknown Artist".into());
    track.album = tags.album;
    track.album_artist = tags.album_artist;
    track.genre = tags.genre;
    track.composer = tags.composer;
    track.disc = tags.disc;
    track.track_number = tags.track_number.filter(|n| *n > 0).map(f64::from);
    track.disk_number = tags.disk_number.filter(|n| *n > 0).map(f64::from);
    track.year = tags.year.map(|y| y as f64);
    track.artwork = stored_artwork.or_else(|| {
        cover.map(|path| LibraryArtwork {
            mime_type: "image/png".into(),
            src: Some(artwork_src(&path)),
            ..Default::default()
        })
    });
    track.duration = if tags.duration.is_finite() {
        tags.duration
    } else {
        0.0
    };
    track.audio_format = Some(tags.container.unwrap_or_else(|| ext.to_uppercase()));
    track.sample_rate = tags.sample_rate.map(f64::from);
    track.bit_depth = tags.bits_per_sample;
    track.bit_rate = tags.bit_rate;
    track.bpm = tags.bpm.filter(|b| *b != 0.0);
    track.bpm_source = track.bpm.map(|_| "metadata".into());
    track.replay_gain_db = tags.replay_gain_track_db.filter(|db| db.is_finite());
    track.replay_gain_album_db = tags.replay_gain_album_db.filter(|db| db.is_finite());
    track.replay_gain_peak = tags.replay_gain_track_peak;
    track.replay_gain_album_peak = tags.replay_gain_album_peak;
    Ok(track)
}

/// Existing artwork whose file is still on disk.
fn available_artwork(existing: Option<&LibraryTrack>) -> Option<LibraryArtwork> {
    let existing = existing?;
    let file = existing.artwork_file()?;
    Path::new(&file)
        .exists()
        .then(|| existing.artwork.clone())
        .flatten()
}

/// Compares two paths case-insensitively without allocating for ASCII paths, matching
/// `a.to_lowercase().cmp(&b.to_lowercase()).then(a.cmp(b))`.
fn cmp_paths_case_insensitive(a: &str, b: &str) -> std::cmp::Ordering {
    if a.is_ascii() && b.is_ascii() {
        for (&ab, &bb) in a.as_bytes().iter().zip(b.as_bytes().iter()) {
            let ord = ab.to_ascii_lowercase().cmp(&bb.to_ascii_lowercase());
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
        }
        return a.len().cmp(&b.len()).then_with(|| a.cmp(b));
    }
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| a.cmp(b))
}

type TagReadOutcome = Result<(TrackTags, Option<String>), TagReadError>;

fn read_batch(
    files: &[&FoundFile],
    include_picture: &[bool],
    artwork_dir: &Path,
    folder_artwork: bool,
) -> Vec<TagReadOutcome> {
    if files.len() <= 1 {
        return files
            .iter()
            .zip(include_picture)
            .map(|(file, picture)| read_one_file(file, *picture, artwork_dir, folder_artwork))
            .collect();
    }
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(2, 8)
        .min(files.len());
    let next_index = AtomicUsize::new(0);
    let results: Vec<Mutex<Option<TagReadOutcome>>> =
        (0..files.len()).map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                let idx = next_index.fetch_add(1, Ordering::Relaxed);
                if idx >= files.len() {
                    break;
                }
                let result = read_one_file(
                    files[idx],
                    include_picture[idx],
                    artwork_dir,
                    folder_artwork,
                );
                if let Ok(mut slot) = results[idx].lock() {
                    *slot = Some(result);
                }
            });
        }
    });
    results
        .into_iter()
        .map(|slot| {
            slot.into_inner()
                .ok()
                .flatten()
                .unwrap_or_else(|| Err(TagReadError::Format("reader stopped".into())))
        })
        .collect()
}

fn read_one_file(
    file: &FoundFile,
    include_picture: bool,
    artwork_dir: &Path,
    folder_artwork: bool,
) -> Result<(TrackTags, Option<String>), TagReadError> {
    let path = Path::new(&file.path);
    read_track_tags(path, include_picture).map(|mut tags| {
        let embedded = tags.picture.take();
        let beside = || {
            (include_picture && folder_artwork)
                .then(|| folder_art::read_beside(path))
                .flatten()
        };
        let cover = embedded
            .or_else(beside)
            .and_then(|bytes| playhead_core::artwork::store_cover(artwork_dir, &bytes).ok())
            .map(|path| path.to_string_lossy().into_owned());
        (tags, cover)
    })
}

/// Reads one file's tags into a library track, the way a scan does (used after saving tags).
pub fn read_track(
    path: &Path,
    folder_id: &str,
    artwork_dir: &Path,
    existing: Option<&LibraryTrack>,
) -> Result<LibraryTrack, ScanError> {
    let metadata = std::fs::metadata(path).map_err(|error| ScanError::Read {
        code: playhead_core::tags::io_error_code(&error).into(),
        message: error.to_string(),
    })?;
    let file = FoundFile {
        path: path.to_string_lossy().into_owned(),
        size: metadata.len(),
        modified_ms: metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            // The same arithmetic as Node's `mtimeMs`, as the folder walker does.
            .map_or(0.0, |time| {
                time.as_secs() as f64 * 1000.0 + f64::from(time.subsec_nanos()) / 1e6
            }),
        created_ms: file_created_ms(&metadata),
        changed_ms: file_changed_ms(&metadata),
    };
    let tags = read_batch(&[&file], &[true], artwork_dir, true)
        .pop()
        .unwrap_or_else(|| Err(TagReadError::Format("reader stopped".into())));
    track_from_tags(&file, tags, folder_id, None, existing)
}

/// Walks `folder_path` and reads every changed audio file's tags. Unchanged tracks are reused.
pub fn scan_folder(
    folder_path: &str,
    options: &ScanOptions,
    existing: &HashMap<String, LibraryTrack>,
    artwork_dir: &Path,
    cancel: &AtomicBool,
    on_progress: impl FnMut(ScanProgress),
) -> Result<ScannedFolder, ScanError> {
    scan_folder_with_reread(
        folder_path,
        options,
        existing,
        &ForceReread::None,
        artwork_dir,
        cancel,
        on_progress,
    )
}

/// Walks `folder_path` and reads changed audio files plus any files named by `force`.
pub fn scan_folder_with_reread(
    folder_path: &str,
    options: &ScanOptions,
    existing: &HashMap<String, LibraryTrack>,
    force: &ForceReread,
    artwork_dir: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(ScanProgress),
) -> Result<ScannedFolder, ScanError> {
    if !Path::new(folder_path).is_dir() {
        return Err(ScanError::NotAFolder);
    }
    let folder_id = make_id(folder_path);
    let mut progress = ScanProgress {
        phase: ScanPhase::Discovering,
        discovered: 0,
        processed: 0,
        directories: 0,
    };
    on_progress(progress);
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(8);
    let mut walk_extensions: Vec<String> = options
        .extensions
        .iter()
        .map(|e| e.to_lowercase())
        .collect();
    if !walk_extensions.iter().any(|e| e == ".cue") {
        walk_extensions.push(".cue".into());
    }
    let mut walker = FolderWalker::start_ignoring(
        Path::new(folder_path),
        walk_extensions,
        options.ignored_folders.iter().cloned(),
        threads,
    );
    let mut all_files: Vec<FoundFile> = Vec::new();
    let mut last_report = Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            walker.stop();
            return Err(ScanError::Cancelled);
        }
        let step = walker
            .next(WALK_BATCH, Duration::from_millis(100))
            .map_err(|error| match error {
                WalkError::Cancelled => ScanError::Cancelled,
                other => ScanError::Walk(other.to_string()),
            })?;
        all_files.extend(step.files);
        progress.discovered = all_files.len();
        progress.directories = step.directories;
        if last_report.elapsed() > Duration::from_millis(200) {
            last_report = Instant::now();
            on_progress(progress);
        }
        if step.done {
            break;
        }
    }
    walker.stop();
    let mut files: Vec<FoundFile> = Vec::with_capacity(all_files.len());
    let mut cue_files: Vec<FoundFile> = Vec::new();
    for f in all_files {
        if extension(&f.path).eq_ignore_ascii_case("cue") {
            cue_files.push(f);
        } else {
            files.push(f);
        }
    }
    files.sort_by(|a, b| cmp_paths_case_insensitive(&a.path, &b.path));
    cue_files.sort_by(|a, b| cmp_paths_case_insensitive(&a.path, &b.path));
    progress.phase = ScanPhase::Reading;
    on_progress(progress);

    let mut tracks: Vec<Option<LibraryTrack>> = vec![None; files.len()];
    let mut to_read = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let forced = force.includes(&file.path);
        match existing.get(&make_id(&file.path)) {
            Some(track) if !forced && is_unchanged(track, file) => {
                tracks[index] = Some(LibraryTrack {
                    folder_id: folder_id.clone(),
                    file_created_at: file.created_ms,
                    ..track.clone()
                });
                progress.processed += 1;
            }
            _ => to_read.push(index),
        }
    }
    on_progress(progress);
    for batch in to_read.chunks(READ_BATCH) {
        if cancel.load(Ordering::Relaxed) {
            return Err(ScanError::Cancelled);
        }
        let batch_files: Vec<&FoundFile> = batch.iter().map(|&i| &files[i]).collect();
        let stored: Vec<Option<LibraryArtwork>> = batch_files
            .iter()
            .map(|file| {
                if force.includes(&file.path) {
                    return None;
                }
                // Only reuse cached artwork when the file on disk did not change (e.g. a scanner
                // metadata_version bump). Any modified file must re-read its embedded/folder art.
                existing
                    .get(&make_id(&file.path))
                    .filter(|track| is_same_file(track, file))
                    .and_then(|track| available_artwork(Some(track)))
            })
            .collect();
        let pictures: Vec<bool> = stored.iter().map(Option::is_none).collect();
        let results = read_batch(&batch_files, &pictures, artwork_dir, options.folder_artwork);
        for ((&index, result), stored) in batch.iter().zip(results).zip(stored) {
            let file = &files[index];
            tracks[index] = Some(track_from_tags(
                file,
                result,
                &folder_id,
                stored,
                existing.get(&make_id(&file.path)),
            )?);
        }
        progress.processed += batch.len();
        on_progress(progress);
    }
    let raw_tracks: Vec<LibraryTrack> = tracks.into_iter().flatten().collect();
    let tracks = expand_cue_sheets(raw_tracks, &cue_files, &folder_id);
    let name = Path::new(folder_path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(ScannedFolder {
        folder: LibraryFolder {
            id: folder_id,
            name,
            path: folder_path.to_string(),
            track_ids: tracks.iter().map(|track| track.id.clone()).collect(),
            metadata_version: Some(METADATA_VERSION),
            extra: Default::default(),
        },
        tracks,
    })
}

/// Expands `.cue` sheets into virtual per-track entries and replaces their unsplit single-file
/// backing audio track so lossless album rips appear as individual gapless tracks.
fn expand_cue_sheets(
    tracks: Vec<LibraryTrack>,
    cue_files: &[FoundFile],
    folder_id: &str,
) -> Vec<LibraryTrack> {
    if cue_files.is_empty() {
        return tracks;
    }
    let by_path: HashMap<String, &LibraryTrack> =
        tracks.iter().map(|t| (t.path.clone(), t)).collect();
    let mut replaced_paths = std::collections::HashSet::new();
    let mut cue_tracks_by_backing: HashMap<String, Vec<LibraryTrack>> = HashMap::new();

    for cue_file in cue_files {
        let Ok(sheet) = playhead_core::cue::parse_cue_file(Path::new(&cue_file.path)) else {
            continue;
        };
        if sheet.tracks.len() < 2 {
            continue;
        }
        for cue in sheet.tracks {
            let audio_path = cue.audio_path.to_string_lossy().into_owned();
            let Some(&backing) = by_path.get(&audio_path) else {
                continue;
            };
            replaced_paths.insert(audio_path.clone());
            let duration = match cue.end_seconds {
                Some(end) => (end - cue.start_seconds).max(0.0),
                None => (backing.duration - cue.start_seconds).max(0.0),
            };
            let virtual_id = make_id(&format!("{audio_path}#cue:{:02}", cue.track_number));
            let virtual_track = LibraryTrack {
                id: virtual_id,
                source: backing.source.clone(),
                path: audio_path.clone(),
                file_name: backing.file_name.clone(),
                file_size: backing.file_size,
                file_modified_at: backing.file_modified_at,
                file_changed_at: backing.file_changed_at,
                file_created_at: backing.file_created_at,
                title: cue.title,
                artist: cue
                    .artist
                    .unwrap_or_else(|| backing.artist.clone()),
                album: cue.album.or_else(|| backing.album.clone()),
                album_artist: cue.album_artist.or_else(|| backing.album_artist.clone()),
                genre: cue.genre.or_else(|| backing.genre.clone()),
                track_number: Some(f64::from(cue.track_number)),
                disk_number: cue.disc_number.map(f64::from).or(backing.disk_number),
                year: cue.year.map(|y| y as f64).or(backing.year),
                artwork: backing.artwork.clone(),
                duration,
                audio_format: backing.audio_format.clone(),
                sample_rate: backing.sample_rate,
                bit_depth: backing.bit_depth,
                bit_rate: backing.bit_rate,
                replay_gain_db: backing.replay_gain_db,
                replay_gain_album_db: backing.replay_gain_album_db,
                replay_gain_peak: backing.replay_gain_peak,
                replay_gain_album_peak: backing.replay_gain_album_peak,
                cue_start: Some(cue.start_seconds),
                cue_end: cue.end_seconds,
                metadata_version: Some(METADATA_VERSION),
                folder_id: folder_id.to_string(),
                ..Default::default()
            };
            cue_tracks_by_backing
                .entry(audio_path)
                .or_default()
                .push(virtual_track);
        }
    }

    if replaced_paths.is_empty() {
        return tracks;
    }
    let mut expanded = Vec::with_capacity(tracks.len());
    for track in tracks {
        if let Some(virtuals) = cue_tracks_by_backing.remove(&track.path) {
            expanded.extend(virtuals);
        } else if !replaced_paths.contains(&track.path) {
            expanded.push(track);
        }
    }
    expanded
}

#[cfg(test)]
mod tests {
    use super::*;
    use playhead_core::tags::{write_track_tags, Picture, TagChanges};

    fn minimal_mp3() -> Vec<u8> {
        // Four valid MPEG1 Layer III frames (128 kbps, 44.1 kHz, 417 bytes each) so the
        // container prober recognises the stream.
        let mut frame = vec![0u8; 417];
        frame[0] = 0xff;
        frame[1] = 0xfb;
        frame[2] = 0x90;
        frame[3] = 0x00;
        let mut bytes = Vec::with_capacity(frame.len() * 4);
        for _ in 0..4 {
            bytes.extend_from_slice(&frame);
        }
        bytes
    }

    #[test]
    fn file_created_updates_even_when_tags_cannot_be_read() {
        let file = FoundFile {
            path: "track.mp3".into(),
            size: 0,
            modified_ms: 0.0,
            created_ms: Some(1234),
            changed_ms: None,
        };
        let cached = LibraryTrack {
            title: "Cached".into(),
            ..Default::default()
        };
        let tags = Err(TagReadError::Format("bad tags".into()));
        let track = track_from_tags(&file, tags, "folder", None, Some(&cached)).unwrap();
        assert_eq!(track.file_created_at, file.created_ms);
        assert_eq!(track.title, cached.title);
    }

    #[test]
    fn file_created_rescan() {
        let dir = tempfile::tempdir().unwrap();
        let song = dir.path().join("track.mp3");
        std::fs::write(&song, minimal_mp3()).unwrap();
        let scan = |existing: &HashMap<String, LibraryTrack>| {
            scan_folder(
                dir.path().to_str().unwrap(),
                &ScanOptions::formats(&[".mp3".into()]),
                existing,
                &dir.path().join("artwork"),
                &AtomicBool::new(false),
                |_| {},
            )
            .unwrap()
            .tracks
            .remove(0)
        };
        let expected = song.metadata().unwrap().created().ok().map(|time| {
            time.duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as i64
        });
        let mut track = scan(&HashMap::new());
        assert_eq!(track.file_created_at, expected);
        track.file_created_at = None;
        track.title = "Cached".into();
        let existing = HashMap::from([(track.id.clone(), track)]);
        let rescanned = scan(&existing);
        assert_eq!(rescanned.file_created_at, expected);
        assert_eq!(rescanned.title, "Cached");

        std::fs::write(
            dir.path().join("track.cue"),
            r#"FILE "track.mp3" MP3
  TRACK 01 AUDIO
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    INDEX 01 00:00:04
"#,
        )
        .unwrap();
        let cue = scan(&existing);
        assert_eq!(cue.cue_start, Some(0.0));
        assert_eq!(cue.file_created_at, expected);
    }

    #[test]
    fn rescan_rereads_updated_tags_and_artwork_for_modified_files() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("music");
        let artwork = dir.path().join("artwork");
        std::fs::create_dir_all(&music).unwrap();
        let song = music.join("track.mp3");
        std::fs::write(&song, minimal_mp3()).unwrap();

        write_track_tags(
            &song,
            &TagChanges {
                title: Some("Original Title".into()),
                artists: Some(vec!["Original Artist".into()]),
                picture: Some(Picture {
                    mime_type: "image/png".into(),
                    data: b"cover-bytes-version-1".to_vec(),
                }),
                ..Default::default()
            },
        )
        .unwrap();

        let options = ScanOptions::formats(&[".mp3".into()]);
        let cancel = AtomicBool::new(false);
        let first = scan_folder(
            music.to_str().unwrap(),
            &options,
            &HashMap::new(),
            &artwork,
            &cancel,
            |_| {},
        )
        .unwrap();
        assert_eq!(first.tracks.len(), 1);
        let original = &first.tracks[0];
        assert_eq!(original.title, "Original Title");
        assert_eq!(original.artist, "Original Artist");
        let original_art = original.artwork.as_ref().and_then(|a| a.src.clone());
        assert!(original_art.is_some());

        // External tagger updates both text tags and cover art.
        write_track_tags(
            &song,
            &TagChanges {
                title: Some("Updated Title".into()),
                artists: Some(vec!["Updated Artist".into()]),
                picture: Some(Picture {
                    mime_type: "image/png".into(),
                    data: b"cover-bytes-version-2-different-art".to_vec(),
                }),
                ..Default::default()
            },
        )
        .unwrap();
        // Both writes can land in one clock tick and keep the size, so date the edit clearly later.
        std::fs::File::options()
            .write(true)
            .open(&song)
            .unwrap()
            .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(2))
            .unwrap();

        let existing: HashMap<String, LibraryTrack> = first
            .tracks
            .iter()
            .map(|t| (t.id.clone(), t.clone()))
            .collect();
        let second = scan_folder(
            music.to_str().unwrap(),
            &options,
            &existing,
            &artwork,
            &cancel,
            |_| {},
        )
        .unwrap();
        let updated = &second.tracks[0];
        assert_eq!(updated.title, "Updated Title");
        assert_eq!(updated.artist, "Updated Artist");
        let updated_art = updated.artwork.as_ref().and_then(|a| a.src.clone());
        assert!(updated_art.is_some());
        assert_ne!(updated_art, original_art);

        // Even if an external tool preserves size, mtime and ctime, ForceReread::Paths re-reads
        // both text tags and cover art.
        let mut stale_same_stat = updated.clone();
        stale_same_stat.title = "Stale Title".into();
        stale_same_stat.artwork = original.artwork.clone();
        let mut fake_existing = HashMap::new();
        fake_existing.insert(stale_same_stat.id.clone(), stale_same_stat);
        let mut forced_paths = HashSet::new();
        forced_paths.insert(updated.path.clone());
        let forced = scan_folder_with_reread(
            music.to_str().unwrap(),
            &options,
            &fake_existing,
            &ForceReread::Paths(forced_paths),
            &artwork,
            &cancel,
            |_| {},
        )
        .unwrap();
        assert_eq!(forced.tracks[0].title, "Updated Title");
        assert_eq!(
            forced.tracks[0].artwork.as_ref().and_then(|a| a.src.clone()),
            updated_art
        );
    }
}
