//! Verdicts kept beside the BPM and loudness caches (`<track id>.lossless.json`), checked
//! against the file's size and modification time like they are.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::Verdict;
use crate::artwork::write_atomically_no_sync;
use crate::cache::{cache_file_name, js_number, matches_source, number, source_stats};

const VERSION: f64 = 1.0;

fn verdict_path(directory: &Path, track_id: &str) -> PathBuf {
    directory.join(cache_file_name(track_id, ".lossless.json"))
}

/// The cached verdict, or `None` when there's none or the file changed since.
pub fn read_verdict(directory: &Path, track_id: &str, path: &str) -> Option<Verdict> {
    let source = source_stats(path).ok()?;
    let raw = fs::read_to_string(verdict_path(directory, track_id)).ok()?;
    let entry: Value = serde_json::from_str(&raw).ok()?;
    if number(&entry, "version") != Some(VERSION) || !matches_source(&entry, source) {
        return None;
    }
    let cutoff = number(&entry, "cutoffHz");
    match (entry.get("verdict")?.as_str()?, cutoff) {
        ("genuine", _) => Some(Verdict::Genuine),
        ("unknown", _) => Some(Verdict::Unknown),
        ("lossy", Some(cutoff_hz)) => Some(Verdict::Lossy { cutoff_hz }),
        ("upsampled", Some(cutoff_hz)) => Some(Verdict::Upsampled { cutoff_hz }),
        _ => None,
    }
}

pub fn write_verdict(
    directory: &Path,
    track_id: &str,
    path: &str,
    verdict: Verdict,
) -> io::Result<()> {
    let source = source_stats(path)?;
    let (name, cutoff) = match verdict {
        Verdict::Genuine => ("genuine", None),
        Verdict::Unknown => ("unknown", None),
        Verdict::Lossy { cutoff_hz } => ("lossy", Some(cutoff_hz)),
        Verdict::Upsampled { cutoff_hz } => ("upsampled", Some(cutoff_hz)),
    };
    let cutoff = cutoff.map_or_else(|| "null".to_string(), |hz| js_number(hz.round()));
    let json = format!(
        "{{\"version\":1,\"size\":{},\"mtimeMs\":{},\"verdict\":\"{name}\",\"cutoffHz\":{cutoff}}}\n",
        js_number(source.size),
        js_number(source.mtime_ms),
    );
    fs::create_dir_all(directory)?;
    write_atomically_no_sync(&verdict_path(directory, track_id), json.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdicts_round_trip_until_the_file_changes() {
        let directory =
            std::env::temp_dir().join(format!("playhead-lossless-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("song.flac");
        fs::write(&source, b"audio").unwrap();
        let source = source.to_string_lossy().into_owned();
        let lossy = Verdict::Lossy {
            cutoff_hz: 16_000.0,
        };
        write_verdict(&directory, "track/1", &source, lossy).unwrap();
        assert_eq!(read_verdict(&directory, "track/1", &source), Some(lossy));
        fs::write(&source, b"longer audio").unwrap();
        assert_eq!(read_verdict(&directory, "track/1", &source), None);
        fs::remove_dir_all(&directory).unwrap();
    }
}
