//! The waveform and BPM caches, in the files the JavaScript versions wrote, so existing caches
//! keep working and either version can read the other's.
//!
//! - BPM: `<encodeURIComponent(trackId)>.bpm.json`, one JSON object and a newline.
//! - Waveform: `<encodeURIComponent(trackId)>.wf`: "PHWF1\n", a JSON header and a newline, then one
//!   signed byte per peak. The directory is kept under a size limit by deleting the files used
//!   least recently; reading a file marks it as used.
//!
//! A name that would pass the 255-byte file name limit is `sha1-<hex of the track id>` instead,
//! with the same extension.

use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use sha1::{Digest, Sha1};

use crate::artwork::write_atomically_no_sync;

const CACHE_VERSION: f64 = 1.0;
const WAVEFORM_MAGIC: &[u8] = b"PHWF1\n";
pub const WAVEFORM_PEAK_RATE: f64 = 20.0;
pub const WAVEFORM_MAX_PEAKS: usize = 24_000;
const WAVEFORM_CHANNELS: usize = 1;
pub const WAVEFORM_MAX_BYTES: u64 = 256 * 1024 * 1024;

/// `encodeURIComponent`.
pub fn encode_uri_component(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The longest file name most file systems accept, in bytes.
const MAX_FILE_NAME_BYTES: usize = 255;

/// The cache file name for a track. Track ids are usually file paths, and a long path encodes to
/// a name the file system refuses, so those are named by a hash of the id instead. Shorter names
/// stay as they were, so existing caches keep working.
pub fn cache_file_name(track_id: &str, extension: &str) -> String {
    let encoded = encode_uri_component(track_id);
    if encoded.len() + extension.len() <= MAX_FILE_NAME_BYTES {
        return format!("{encoded}{extension}");
    }
    let hash: String = Sha1::digest(track_id.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("sha1-{hash}{extension}")
}

/// A number the way `JSON.stringify` writes it.
pub(crate) fn js_number(value: f64) -> String {
    if !value.is_finite() {
        return "null".into();
    }
    if value.fract() == 0.0 && value.abs() < 1e21 {
        return format!("{}", value as i128);
    }
    format!("{value}")
}

fn millis(time: SystemTime) -> f64 {
    time.duration_since(UNIX_EPOCH)
        .map(|time| time.as_secs() as f64 * 1000.0 + f64::from(time.subsec_nanos()) / 1e6)
        .unwrap_or(0.0)
}

/// The size and modification time a cache entry is checked against.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SourceStats {
    pub(crate) size: f64,
    pub(crate) mtime_ms: f64,
}

pub(crate) fn source_stats(path: &str) -> io::Result<SourceStats> {
    let metadata = fs::metadata(path)?;
    Ok(SourceStats {
        size: metadata.len() as f64,
        mtime_ms: metadata.modified().map(millis).unwrap_or(0.0),
    })
}

pub(crate) fn number(value: &Value, key: &str) -> Option<f64> {
    value.get(key)?.as_f64()
}

pub(crate) fn matches_source(value: &Value, source: SourceStats) -> bool {
    number(value, "size") == Some(source.size)
        && number(value, "mtimeMs").map(f64::trunc) == Some(source.mtime_ms.trunc())
}

fn is_valid_bpm(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

#[derive(Debug, Clone, PartialEq)]
pub struct BpmEntry {
    pub bpm: f64,
    pub tempo: f64,
    pub analyzed_at: String,
}

fn bpm_path(directory: &Path, track_id: &str) -> PathBuf {
    directory.join(cache_file_name(track_id, ".bpm.json"))
}

fn bpm_source_stats(path: &str) -> io::Result<SourceStats> {
    if path.starts_with("soundcloud:") {
        return Ok(SourceStats {
            size: 0.0,
            mtime_ms: 0.0,
        });
    }
    source_stats(path)
}

/// The cached BPM, or `None` when there is none or the file changed since.
pub fn read_bpm(directory: &Path, track_id: &str, path: &str) -> Option<BpmEntry> {
    let source = bpm_source_stats(path).ok()?;
    let raw = fs::read_to_string(bpm_path(directory, track_id)).ok()?;
    let entry: Value = serde_json::from_str(&raw).ok()?;
    let bpm = number(&entry, "bpm")?;
    let tempo = number(&entry, "tempo")?;
    let analyzed_at = match entry.get("analyzedAt")? {
        Value::String(text) if !text.is_empty() => text.clone(),
        _ => return None,
    };
    let valid = number(&entry, "version") == Some(CACHE_VERSION)
        && matches_source(&entry, source)
        && is_valid_bpm(bpm)
        && is_valid_bpm(tempo);
    valid.then_some(BpmEntry {
        bpm,
        tempo,
        analyzed_at,
    })
}

pub fn write_bpm(directory: &Path, track_id: &str, path: &str, entry: &BpmEntry) -> io::Result<()> {
    if !is_valid_bpm(entry.bpm) || !is_valid_bpm(entry.tempo) {
        return Ok(());
    }
    let source = bpm_source_stats(path)?;
    let json = format!(
        "{{\"version\":1,\"size\":{},\"mtimeMs\":{},\"bpm\":{},\"tempo\":{},\"analyzedAt\":{}}}\n",
        js_number(source.size),
        js_number(source.mtime_ms),
        js_number(entry.bpm),
        js_number(entry.tempo),
        serde_json::to_string(&entry.analyzed_at).unwrap_or_else(|_| "\"\"".into()),
    );
    fs::create_dir_all(directory)?;
    write_atomically_no_sync(&bpm_path(directory, track_id), json.as_bytes())
}

fn loudness_path(directory: &Path, track_id: &str) -> PathBuf {
    directory.join(cache_file_name(track_id, ".loudness.json"))
}

/// Reads the cached integrated loudness (dB), or `None` when missing or the source file changed.
pub fn read_loudness(directory: &Path, track_id: &str, path: &str) -> Option<f64> {
    let source = source_stats(path).ok()?;
    let raw = fs::read_to_string(loudness_path(directory, track_id)).ok()?;
    let entry: Value = serde_json::from_str(&raw).ok()?;
    let loudness_db = number(&entry, "loudnessDb")?;
    let valid = number(&entry, "version") == Some(CACHE_VERSION)
        && matches_source(&entry, source)
        && loudness_db.is_finite();
    valid.then_some(loudness_db)
}

/// Persists measured integrated loudness (dB) so Normalize volume applies instantly across launches.
pub fn write_loudness(directory: &Path, track_id: &str, path: &str, loudness_db: f64) -> io::Result<()> {
    if !loudness_db.is_finite() {
        return Ok(());
    }
    let source = source_stats(path)?;
    let json = format!(
        "{{\"version\":1,\"size\":{},\"mtimeMs\":{},\"loudnessDb\":{}}}\n",
        js_number(source.size),
        js_number(source.mtime_ms),
        js_number(loudness_db),
    );
    fs::create_dir_all(directory)?;
    write_atomically_no_sync(&loudness_path(directory, track_id), json.as_bytes())
}

/// Fast check whether a fresh cached loudness measurement exists, reusing known `(size, mtime_ms)`.
pub fn has_valid_loudness(
    directory: &Path,
    track_id: &str,
    path: &str,
    known_stats: Option<(f64, f64)>,
) -> bool {
    let source = match known_stats {
        Some((size, mtime_ms)) if size > 0.0 && mtime_ms > 0.0 => SourceStats { size, mtime_ms },
        _ => match source_stats(path) {
            Ok(stats) => stats,
            Err(_) => return false,
        },
    };
    let Ok(raw) = fs::read_to_string(loudness_path(directory, track_id)) else {
        return false;
    };
    let Ok(entry) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    number(&entry, "version") == Some(CACHE_VERSION)
        && matches_source(&entry, source)
        && number(&entry, "loudnessDb").is_some_and(f64::is_finite)
}

/// Fast check whether a fresh cached BPM exists, reusing known `(size, mtime_ms)` when available
/// to avoid extra `stat()` syscalls on large or network libraries.
pub fn has_valid_bpm(
    directory: &Path,
    track_id: &str,
    path: &str,
    known_stats: Option<(f64, f64)>,
) -> bool {
    let source = match known_stats {
        Some((size, mtime_ms)) if size > 0.0 && mtime_ms > 0.0 => SourceStats { size, mtime_ms },
        _ => match bpm_source_stats(path) {
            Ok(stats) => stats,
            Err(_) => return false,
        },
    };
    let Ok(raw) = fs::read_to_string(bpm_path(directory, track_id)) else {
        return false;
    };
    let Ok(entry) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    let Some(bpm) = number(&entry, "bpm") else {
        return false;
    };
    let Some(tempo) = number(&entry, "tempo") else {
        return false;
    };
    let has_ts = matches!(entry.get("analyzedAt"), Some(Value::String(text)) if !text.is_empty());
    has_ts
        && number(&entry, "version") == Some(CACHE_VERSION)
        && matches_source(&entry, source)
        && is_valid_bpm(bpm)
        && is_valid_bpm(tempo)
}

#[derive(Debug, Clone, PartialEq)]
pub struct WaveformEntry {
    pub duration: f64,
    /// One list of peaks per channel, each between -1 and 1.
    pub peaks: Vec<Vec<f64>>,
}

fn waveform_path(directory: &Path, track_id: &str) -> PathBuf {
    directory.join(cache_file_name(track_id, ".wf"))
}

fn sanitize_duration(duration: f64) -> f64 {
    if duration.is_finite() && duration > 0.0 {
        duration
    } else {
        0.0
    }
}

pub fn waveform_peak_count(duration: f64) -> usize {
    let wanted = (sanitize_duration(duration) * WAVEFORM_PEAK_RATE).ceil() as usize;
    wanted.clamp(1, WAVEFORM_MAX_PEAKS)
}

/// `Math.round(clamp(value, -1, 1) * 127)`, 0 for values that are not numbers.
fn quantize(value: f64) -> i8 {
    if !value.is_finite() {
        return 0;
    }
    ((value.clamp(-1.0, 1.0) * 127.0 + 0.5).floor()).clamp(-127.0, 127.0) as i8
}

pub fn encode_waveform(
    source_size: f64,
    source_mtime_ms: f64,
    duration: f64,
    peaks: &[Vec<f64>],
) -> Vec<u8> {
    let peak_count = waveform_peak_count(duration);
    let header = format!(
        "{{\"version\":1,\"size\":{},\"mtimeMs\":{},\"duration\":{},\"channels\":{WAVEFORM_CHANNELS},\"peakRate\":{},\"maxPeaks\":{WAVEFORM_MAX_PEAKS},\"peakCount\":{peak_count}}}\n",
        js_number(source_size),
        js_number(source_mtime_ms),
        js_number(duration),
        js_number(WAVEFORM_PEAK_RATE),
    );
    let mut bytes =
        Vec::with_capacity(WAVEFORM_MAGIC.len() + header.len() + peak_count * WAVEFORM_CHANNELS);
    bytes.extend_from_slice(WAVEFORM_MAGIC);
    bytes.extend_from_slice(header.as_bytes());
    for channel in 0..WAVEFORM_CHANNELS {
        let values = peaks.get(channel).map(Vec::as_slice).unwrap_or(&[]);
        for index in 0..peak_count {
            bytes.push(quantize(values.get(index).copied().unwrap_or(0.0)) as u8);
        }
    }
    bytes
}

/// The header and peaks, or `None` when the bytes are not a valid cache file of this version.
pub fn decode_waveform(bytes: &[u8]) -> Option<(Value, WaveformEntry)> {
    let rest = bytes.strip_prefix(WAVEFORM_MAGIC)?;
    let header_end = rest.iter().position(|byte| *byte == b'\n')?;
    let header: Value = serde_json::from_slice(&rest[..header_end]).ok()?;
    let duration = number(&header, "duration")?;
    let peak_count = number(&header, "peakCount")?;
    let channels = number(&header, "channels")?;
    let valid = number(&header, "version") == Some(CACHE_VERSION)
        && channels == WAVEFORM_CHANNELS as f64
        && number(&header, "peakRate") == Some(WAVEFORM_PEAK_RATE)
        && number(&header, "maxPeaks") == Some(WAVEFORM_MAX_PEAKS as f64)
        && duration.is_finite()
        && duration > 0.0
        && peak_count.fract() == 0.0
        && peak_count > 0.0;
    if !valid {
        return None;
    }
    let peak_count = peak_count as usize;
    let payload = &rest[header_end + 1..];
    if payload.len() != WAVEFORM_CHANNELS * peak_count {
        return None;
    }
    let peaks = payload
        .chunks(peak_count)
        .map(|channel| {
            channel
                .iter()
                .map(|byte| f64::from(*byte as i8) / 127.0)
                .collect()
        })
        .collect();
    Some((header, WaveformEntry { duration, peaks }))
}

#[derive(Debug, Clone, Copy)]
struct CachedFile {
    size: u64,
    mtime_ms: f64,
}

type DirectoryIndex = HashMap<PathBuf, CachedFile>;

/// The files in each waveform directory, loaded on the first write. Holding the lock also keeps
/// writes to a directory one at a time, as the JavaScript queue did.
fn indexes() -> &'static Mutex<HashMap<PathBuf, DirectoryIndex>> {
    static INDEXES: OnceLock<Mutex<HashMap<PathBuf, DirectoryIndex>>> = OnceLock::new();
    INDEXES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn load_index(directory: &Path) -> DirectoryIndex {
    let Ok(entries) = fs::read_dir(directory) else {
        return HashMap::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".wf"))
        .filter_map(|entry| {
            let metadata = entry
                .metadata()
                .ok()
                .filter(|metadata| metadata.is_file())?;
            Some((
                entry.path(),
                CachedFile {
                    size: metadata.len(),
                    mtime_ms: metadata.modified().map(millis).unwrap_or(0.0),
                },
            ))
        })
        .collect()
}

pub fn read_waveform(directory: &Path, track_id: &str, path: &str) -> Option<WaveformEntry> {
    let file = waveform_path(directory, track_id);
    let source = source_stats(path).ok()?;
    let bytes = fs::read(&file).ok()?;
    let (header, entry) = decode_waveform(&bytes)?;
    if !matches_source(&header, source) {
        return None;
    }
    // Mark it as recently used so pruning keeps it.
    let now = SystemTime::now();
    let touched = fs::File::options()
        .write(true)
        .open(&file)
        .and_then(|handle| {
            handle.set_times(fs::FileTimes::new().set_accessed(now).set_modified(now))
        });
    if touched.is_err() {
        return None;
    }
    if let Some(index) = indexes().lock().unwrap().get_mut(directory) {
        if let Some(cached) = index.get_mut(&file) {
            cached.mtime_ms = millis(now);
        }
    }
    Some(entry)
}

/// Fast check whether a valid cached waveform exists without decoding all peaks or touching mtime.
pub fn has_valid_waveform(
    directory: &Path,
    track_id: &str,
    path: &str,
    known_stats: Option<(f64, f64)>,
) -> bool {
    let file_path = waveform_path(directory, track_id);
    let Ok(file) = fs::File::open(&file_path) else {
        return false;
    };
    let Ok(meta) = file.metadata() else {
        return false;
    };
    let file_len = meta.len() as usize;
    let source = match known_stats {
        Some((size, mtime_ms)) if size > 0.0 && mtime_ms > 0.0 => SourceStats { size, mtime_ms },
        _ => match source_stats(path) {
            Ok(stats) => stats,
            Err(_) => return false,
        },
    };
    let mut reader = BufReader::with_capacity(512, file);
    let mut magic = Vec::with_capacity(16);
    if reader.read_until(b'\n', &mut magic).ok() != Some(WAVEFORM_MAGIC.len())
        || magic.as_slice() != WAVEFORM_MAGIC
    {
        return false;
    }
    let mut header_line = Vec::with_capacity(256);
    let Ok(header_bytes) = reader.read_until(b'\n', &mut header_line) else {
        return false;
    };
    if header_bytes == 0 || *header_line.last().unwrap_or(&0) != b'\n' {
        return false;
    }
    let Ok(header) = serde_json::from_slice::<Value>(&header_line[..header_bytes - 1]) else {
        return false;
    };
    let Some(duration) = number(&header, "duration") else {
        return false;
    };
    let Some(peak_count) = number(&header, "peakCount") else {
        return false;
    };
    let Some(channels) = number(&header, "channels") else {
        return false;
    };
    let valid = number(&header, "version") == Some(CACHE_VERSION)
        && channels == WAVEFORM_CHANNELS as f64
        && number(&header, "peakRate") == Some(WAVEFORM_PEAK_RATE)
        && number(&header, "maxPeaks") == Some(WAVEFORM_MAX_PEAKS as f64)
        && duration.is_finite()
        && duration > 0.0
        && peak_count.fract() == 0.0
        && peak_count > 0.0
        && matches_source(&header, source);
    if !valid {
        return false;
    }
    let expected_len = WAVEFORM_MAGIC.len() + header_bytes + WAVEFORM_CHANNELS * peak_count as usize;
    file_len == expected_len
}

pub fn write_waveform(
    directory: &Path,
    track_id: &str,
    path: &str,
    duration: f64,
    peaks: &[Vec<f64>],
    max_bytes: u64,
) -> io::Result<()> {
    let duration = sanitize_duration(duration);
    if duration <= 0.0 || peaks.is_empty() {
        return Ok(());
    }
    let source = source_stats(path)?;
    let bytes = encode_waveform(source.size, source.mtime_ms, duration, peaks);
    let file = waveform_path(directory, track_id);
    let mut indexes = indexes().lock().unwrap();
    let index = indexes
        .entry(directory.to_path_buf())
        .or_insert_with(|| load_index(directory));
    fs::create_dir_all(directory)?;
    write_atomically_no_sync(&file, &bytes)?;
    index.insert(
        file,
        CachedFile {
            size: bytes.len() as u64,
            mtime_ms: millis(SystemTime::now()),
        },
    );
    prune_index(index, max_bytes);
    Ok(())
}

fn prune_index(index: &mut DirectoryIndex, max_bytes: u64) {
    if index.values().map(|file| file.size).sum::<u64>() <= max_bytes {
        return;
    }
    // Refresh what is on disk before deciding what to delete.
    index.retain(|path, cached| match fs::metadata(path) {
        Ok(metadata) => {
            cached.size = metadata.len();
            cached.mtime_ms = metadata.modified().map(millis).unwrap_or(0.0);
            true
        }
        Err(_) => false,
    });
    let mut files: Vec<(PathBuf, CachedFile)> = index
        .iter()
        .map(|(path, file)| (path.clone(), *file))
        .collect();
    files.sort_by(|a, b| a.1.mtime_ms.total_cmp(&b.1.mtime_ms));
    let mut total: u64 = files.iter().map(|(_, file)| file.size).sum();
    for (path, file) in files {
        if total <= max_bytes {
            break;
        }
        let _ = fs::remove_file(&path);
        index.remove(&path);
        total = total.saturating_sub(file.size);
    }
}

/// Reloads the directory's index and deletes the least recently used files over the limit.
pub fn prune_waveforms(directory: &Path, max_bytes: u64) {
    let mut indexes = indexes().lock().unwrap();
    let index = indexes.entry(directory.to_path_buf()).or_default();
    *index = load_index(directory);
    prune_index(index, max_bytes);
}

/// Deletes every cached waveform.
pub fn clear_waveforms(directory: &Path) -> io::Result<()> {
    let mut indexes = indexes().lock().unwrap();
    indexes.remove(directory);
    match fs::remove_dir_all(directory) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("playhead-cache-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn encodes_like_encode_uri_component_and_json_stringify() {
        assert_eq!(encode_uri_component("a b/c~é"), "a%20b%2Fc~%C3%A9");
        assert_eq!(js_number(1796261413465.3862), "1796261413465.3862");
        assert_eq!(js_number(1700000000000.0), "1700000000000");
        assert_eq!(js_number(0.5), "0.5");
        // Math.round rounds halves up, toward positive infinity.
        assert_eq!(quantize(0.5), 64);
        assert_eq!(quantize(-0.5), -63);
        assert_eq!(quantize(f64::NAN), 0);
        assert_eq!(quantize(5.0), 127);
    }

    #[test]
    fn names_long_track_ids_by_their_hash() {
        let short = "a".repeat(246);
        assert_eq!(cache_file_name(&short, ".wf"), format!("{short}.wf"));
        let long = format!("/Music/{}é.mp3", "a".repeat(240));
        let name = cache_file_name(&long, ".bpm.json");
        assert!(name.starts_with("sha1-") && name.ends_with(".bpm.json"));
        assert_eq!(name.len(), 5 + 40 + 9);
        // The same hash Node's crypto gives, so either version finds the other's files.
        assert_eq!(
            cache_file_name(&"x".repeat(300), ".wf"),
            "sha1-02fd68253071f895718c8d41f7ff665abe1a6290.wf"
        );
    }

    #[test]
    fn round_trips_bpm_and_waveforms_against_the_source_file() {
        let directory = temp_dir("roundtrip");
        let source = directory.join("song.mp3");
        fs::write(&source, b"audio").unwrap();
        let source = source.to_string_lossy().into_owned();

        let entry = BpmEntry {
            bpm: 140.0,
            tempo: 139.8,
            analyzed_at: "2026-12-03T00:00:00.000Z".into(),
        };
        write_bpm(&directory, "track/1", &source, &entry).unwrap();
        assert!(directory.join("track%2F1.bpm.json").is_file());
        assert_eq!(read_bpm(&directory, "track/1", &source), Some(entry));

        write_loudness(&directory, "track/1", &source, -14.2).unwrap();
        assert_eq!(read_loudness(&directory, "track/1", &source), Some(-14.2));
        assert!(has_valid_loudness(&directory, "track/1", &source, None));

        write_waveform(
            &directory,
            "track",
            &source,
            0.2,
            &[vec![0.5, -1.0, 0.25]],
            WAVEFORM_MAX_BYTES,
        )
        .unwrap();
        let read = read_waveform(&directory, "track", &source).unwrap();
        assert_eq!(read.duration, 0.2);
        assert_eq!(
            read.peaks,
            vec![vec![64.0 / 127.0, -1.0, 32.0 / 127.0, 0.0]]
        );

        // Rewriting the source invalidates both entries.
        fs::write(&source, b"longer audio").unwrap();
        assert_eq!(read_bpm(&directory, "track/1", &source), None);
        assert_eq!(read_loudness(&directory, "track/1", &source), None);
        assert_eq!(read_waveform(&directory, "track", &source), None);
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn prunes_the_least_recently_used_waveforms() {
        let directory = temp_dir("prune");
        let source = directory.join("song.mp3");
        fs::write(&source, b"audio").unwrap();
        let source = source.to_string_lossy().into_owned();
        let peaks = vec![vec![0.1; 200]];
        for id in ["a", "b", "c"] {
            write_waveform(&directory, id, &source, 10.0, &peaks, u64::MAX).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // Reading "a" makes "b" the oldest.
        assert!(read_waveform(&directory, "a", &source).is_some());
        let size = fs::metadata(directory.join("a.wf")).unwrap().len();
        prune_waveforms(&directory, size * 2);
        assert!(directory.join("a.wf").is_file());
        assert!(!directory.join("b.wf").exists());
        assert!(directory.join("c.wf").is_file());
        clear_waveforms(&directory).unwrap();
        assert!(!directory.exists());
    }
}
