//! Where the spectrogram's axis ticks fall and how its numbers read.

use playhead_model::records::LibraryTrack;

/// Tick spacings tried for the frequency axis, in Hz, smallest first.
const HZ_STEPS: [f64; 6] = [1_000.0, 2_000.0, 4_000.0, 5_000.0, 10_000.0, 20_000.0];
/// Tick spacings tried for the time axis, in seconds.
const SECOND_STEPS: [f64; 10] = [
    5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 900.0, 1_800.0,
];

/// Frequencies to label, from 0 Hz up to `nyquist_hz`, at most `max` of them.
pub fn frequency_ticks(nyquist_hz: f64, max: usize) -> Vec<f64> {
    ticks(nyquist_hz, &HZ_STEPS, max)
}

/// Times to label, from 0 up to `duration` seconds, at most `max` of them.
pub fn time_ticks(duration: f64, max: usize) -> Vec<f64> {
    ticks(duration, &SECOND_STEPS, max)
}

fn ticks(end: f64, steps: &[f64], max: usize) -> Vec<f64> {
    let max = max.max(2);
    let step = steps
        .iter()
        .copied()
        .find(|step| ((end / step).floor() as usize) < max)
        .unwrap_or_else(|| (end / (max - 1) as f64).max(1.0));
    let count = (end / step).floor() as usize;
    (0..=count).map(|index| index as f64 * step).collect()
}

/// "16 kHz", "22.05 kHz".
pub fn khz(hz: f64) -> String {
    let khz = hz / 1_000.0;
    let text = format!("{khz:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text} kHz")
}

/// "0:00", "4:05", "1:02:03".
pub fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let (hours, minutes, secs) = (total / 3_600, total / 60 % 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes}:{secs:02}")
    }
}

/// What the file is, the way Spek's header says it: "FLAC · 24-bit · 96 kHz · Stereo · 2,834
/// kbps · 5:12". Values the decoder read win over the library's.
pub fn file_summary(
    track: &LibraryTrack,
    sample_rate: Option<u32>,
    bits: Option<u8>,
    channels: Option<usize>,
) -> String {
    let mut parts = Vec::new();
    if let Some(format) = track.audio_format.as_deref().filter(|f| !f.is_empty()) {
        parts.push(format.to_uppercase());
    }
    if let Some(bits) = bits.or(track.bit_depth).filter(|bits| *bits > 1) {
        parts.push(format!("{bits}-bit"));
    }
    let rate = sample_rate
        .map(f64::from)
        .or(track.sample_rate)
        .filter(|rate| *rate > 0.0);
    if let Some(rate) = rate {
        parts.push(khz(rate));
    }
    match channels {
        Some(1) => parts.push("Mono".into()),
        Some(2) => parts.push("Stereo".into()),
        Some(n) if n > 2 => parts.push(format!("{n} channels")),
        _ => {}
    }
    if let Some(rate) = track.bit_rate.filter(|rate| *rate > 0.0) {
        parts.push(format!(
            "{} kbps",
            thousands((rate / 1_000.0).round() as u64)
        ));
    }
    if track.duration > 0.0 {
        parts.push(clock(track.duration));
    }
    parts.join(" · ")
}

fn thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequency_ticks_fit_the_axis() {
        assert_eq!(
            frequency_ticks(22_050.0, 12),
            (0..=11).map(|i| i as f64 * 2_000.0).collect::<Vec<_>>()
        );
        assert_eq!(frequency_ticks(48_000.0, 12).last(), Some(&45_000.0));
        assert_eq!(frequency_ticks(96_000.0, 12)[1], 10_000.0);
    }

    #[test]
    fn time_ticks_fit_the_axis() {
        assert_eq!(time_ticks(312.0, 10)[1], 60.0);
        assert_eq!(time_ticks(40.0, 10)[1], 5.0);
        assert_eq!(time_ticks(3_600.0, 10)[1], 600.0);
    }

    #[test]
    fn numbers_read_plainly() {
        assert_eq!(khz(16_000.0), "16 kHz");
        assert_eq!(khz(22_050.0), "22.05 kHz");
        assert_eq!(khz(44_100.0), "44.1 kHz");
        assert_eq!(clock(245.0), "4:05");
        assert_eq!(clock(3_723.0), "1:02:03");
        assert_eq!(thousands(2_834), "2,834");
        assert_eq!(thousands(320), "320");
    }
}
