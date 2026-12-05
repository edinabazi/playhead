//! Is a "lossless" file really lossless? Short stretches from across the track are averaged into
//! one spectrum, and its top end is read for the hole a lossy encoder leaves (see `spectrum`).
//! It's a heuristic: callers say "suspected", never "fake".

mod cache;
mod fft;
mod spectrum;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

pub use cache::{read_verdict, write_verdict};
pub use spectrum::Verdict;

use crate::decode::AudioFile;
use crate::error::{CoreError, Result};
use spectrum::{Spectrum, FRAME};

/// Places in the track that are sampled, and frames read at each.
const SPOTS: usize = 24;
const FRAMES_PER_SPOT: usize = 3;

/// Extensions whose files claim to be lossless.
const LOSSLESS: [&str; 7] = ["flac", "wav", "aif", "aiff", "wv", "ape", "alac"];

/// Whether a file at `path` (with the library's `audio_format` and `bit_rate`) claims to be
/// lossless. An `.m4a` can be AAC or ALAC; only a lossless bit rate makes it ALAC.
pub fn claims_lossless(path: &str, bit_rate: Option<f64>) -> bool {
    let extension = Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    LOSSLESS.contains(&extension.as_str())
        || (extension == "m4a" && bit_rate.is_some_and(|rate| rate >= 500_000.0))
}

/// Checks one file. DSD files have no such top end to read, so they're `Unknown`.
pub fn check_file(path: &Path, cancel: &AtomicBool) -> Result<Verdict> {
    let mut file = AudioFile::open(path)?;
    if file.is_dsd {
        return Ok(Verdict::Unknown);
    }
    let channels = file.channels.max(1);
    let duration = file
        .num_frames
        .map(|frames| frames as f64 / f64::from(file.sample_rate))
        .or(file.duration)
        .unwrap_or(0.0);
    let mut spectrum = Spectrum::new(file.sample_rate);
    let mut decoded = Vec::new();
    let mut mono: Vec<f32> = Vec::with_capacity(FRAME * FRAMES_PER_SPOT);
    let spots = if duration > 0.0 { SPOTS } else { 1 };
    for spot in 0..spots {
        if cancel.load(Ordering::Relaxed) {
            return Err(CoreError::Cancelled);
        }
        // From 5% to 95% in, so intros and fades don't dominate.
        let at = duration * (0.05 + 0.9 * spot as f64 / spots.max(2) as f64);
        if duration > 0.0 && file.seek(at).is_err() {
            continue;
        }
        mono.clear();
        while mono.len() < FRAME * FRAMES_PER_SPOT {
            decoded.clear();
            if file.next_chunk(&mut decoded)?.is_none() {
                break;
            }
            mono.extend(
                decoded
                    .chunks_exact(channels)
                    .map(|frame| frame.iter().sum::<f32>() / channels as f32),
            );
        }
        for frame in mono.as_chunks::<FRAME>().0.iter().take(FRAMES_PER_SPOT) {
            spectrum.add(frame);
        }
    }
    Ok(spectrum.verdict())
}

/// What a verdict means, for a person: `None` when there's nothing to flag.
pub fn describe(verdict: Verdict) -> Option<String> {
    let khz = |hz: f64| format!("{:.1} kHz", hz / 1_000.0);
    match verdict {
        Verdict::Lossy { cutoff_hz } => {
            let like = match cutoff_hz {
                hz if hz <= 17_000.0 => "a 128 kbps MP3",
                hz if hz <= 18_000.0 => "a 160 kbps MP3",
                hz if hz <= 19_200.0 => "a 192 kbps MP3",
                _ => "a 256 kbps MP3 or AAC",
            };
            Some(format!("Stops at {}, like {like}", khz(cutoff_hz)))
        }
        Verdict::Upsampled { cutoff_hz } => Some(format!(
            "Nothing above {}: likely upsampled from CD quality",
            khz(cutoff_hz)
        )),
        Verdict::Genuine | Verdict::Unknown => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lossless_files_are_checked() {
        assert!(claims_lossless("/m/a.FLAC", None));
        assert!(claims_lossless("/m/a.aiff", None));
        assert!(!claims_lossless("/m/a.mp3", Some(320_000.0)));
        assert!(!claims_lossless("/m/a.m4a", Some(256_000.0)));
        assert!(claims_lossless("/m/a.m4a", Some(900_000.0)));
    }

    #[test]
    fn verdicts_read_as_plain_words() {
        assert_eq!(
            describe(Verdict::Lossy {
                cutoff_hz: 16_020.0
            })
            .as_deref(),
            Some("Stops at 16.0 kHz, like a 128 kbps MP3")
        );
        assert_eq!(describe(Verdict::Genuine), None);
    }
}
