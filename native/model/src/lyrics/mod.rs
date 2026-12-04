//! Lyrics as `shared/lyrics.ts` reads them: LRC text with `[mm:ss.xx]` stamps (and an optional
//! `[offset:]`), or plain text without stamps. Loading from files and tags is in `load.rs`.

mod load;

pub use load::{
    load_track_lyrics, read_lyrics_file, read_selections, sidecar_name, write_selection,
    LyricsSource, TrackLyrics,
};

const MAX_CHARS: usize = 1024 * 1024;
const MAX_LINES: usize = 5000;
pub const TOO_BIG: &str = "Choose a lyrics file smaller than 1 MB.";
pub const TOO_MANY_LINES: &str = "This lyrics file has too many lines.";

#[derive(Clone, Debug, PartialEq)]
pub struct LyricLine {
    /// Seconds from the start; `None` for a line of plain text.
    pub time: Option<f64>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lyrics {
    pub synced: bool,
    pub lines: Vec<LyricLine>,
}

/// A `[mm:ss]`, `[mm:ss.x]` or `<mm:ss.xxx>` stamp at the start of `text`, with its length.
fn stamp(text: &str, open: u8, close: u8) -> Option<(f64, usize)> {
    let bytes = text.as_bytes();
    if bytes.first() != Some(&open) {
        return None;
    }
    let digits = |from: usize, max: usize| {
        let count = bytes[from..]
            .iter()
            .take(max + 1)
            .take_while(|b| b.is_ascii_digit())
            .count();
        (1..=max).contains(&count).then_some(count)
    };
    let minutes_len = digits(1, 4)?;
    let mut at = 1 + minutes_len;
    if bytes.get(at) != Some(&b':') {
        return None;
    }
    at += 1;
    let seconds = bytes.get(at..at + 2)?;
    if !(b'0'..=b'5').contains(&seconds[0]) || !seconds[1].is_ascii_digit() {
        return None;
    }
    let seconds_at = at;
    at += 2;
    let mut fraction = "";
    if matches!(bytes.get(at), Some(b'.' | b':')) {
        let fraction_len = digits(at + 1, 3)?;
        fraction = &text[at + 1..at + 1 + fraction_len];
        at += 1 + fraction_len;
    }
    if bytes.get(at) != Some(&close) {
        return None;
    }
    let minutes: f64 = text[1..1 + minutes_len].parse().ok()?;
    let seconds: f64 = text[seconds_at..seconds_at + 2].parse().ok()?;
    let fraction: f64 = format!("0.{}", if fraction.is_empty() { "0" } else { fraction })
        .parse()
        .ok()?;
    Some((minutes * 60.0 + seconds + fraction, at + 1))
}

/// Every stamp in `row` and the row with stamps (and word stamps) taken out.
fn split_stamps(row: &str) -> (Vec<f64>, String) {
    let mut times = Vec::new();
    let mut text = String::with_capacity(row.len());
    let mut rest = row;
    while let Some(c) = rest.chars().next() {
        if let Some((time, len)) = stamp(rest, b'[', b']') {
            times.push(time);
            rest = &rest[len..];
        } else if let Some((_, len)) = stamp(rest, b'<', b'>') {
            rest = &rest[len..];
        } else {
            text.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    (times, text.trim().to_string())
}

/// `[offset:+500]` on a line of its own, in milliseconds.
fn offset_ms(row: &str) -> Option<f64> {
    let inner = row.trim().strip_prefix('[')?.strip_suffix(']')?;
    let (name, value) = inner.split_once(':')?;
    if !name.eq_ignore_ascii_case("offset") {
        return None;
    }
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

/// Tag lines such as `[ar:Artist]` and broken stamps, which are not lyrics.
fn is_tag_line(row: &str) -> bool {
    let Some(rest) = row.trim_start().strip_prefix('[') else {
        return false;
    };
    let letters = rest.bytes().take_while(|b| b.is_ascii_alphabetic()).count();
    let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    let run = letters.max(digits);
    run > 0 && rest.as_bytes().get(run) == Some(&b':')
}

/// `parseLyrics`: positive offsets make the lyrics come earlier.
pub fn parse_lyrics(text: &str) -> Result<Option<Lyrics>, String> {
    let input = text.strip_prefix('\u{feff}').unwrap_or(text);
    let input = input.replace("\r\n", "\n").replace('\r', "\n");
    let input = input.trim();
    if input.is_empty() {
        return Ok(None);
    }
    if input.encode_utf16().count() > MAX_CHARS {
        return Err(TOO_BIG.into());
    }
    let rows: Vec<&str> = input.split('\n').collect();
    if rows.len() > MAX_LINES {
        return Err(TOO_MANY_LINES.into());
    }
    let offset = rows
        .iter()
        .rev()
        .find_map(|row| offset_ms(row))
        .unwrap_or(0.0)
        / 1000.0;
    let mut timed = Vec::new();
    let mut plain = Vec::new();
    for row in rows {
        let (times, lyric) = split_stamps(row);
        if !times.is_empty() {
            for time in times {
                timed.push(LyricLine {
                    time: Some((time - offset).max(0.0)),
                    text: lyric.clone(),
                });
                if timed.len() > MAX_LINES {
                    return Err(TOO_MANY_LINES.into());
                }
            }
        } else if !is_tag_line(row) {
            plain.push(LyricLine {
                time: None,
                text: row.trim().to_string(),
            });
        }
    }
    if timed.iter().any(|line| !line.text.is_empty()) {
        return Ok(Some(normalize_timed(timed)));
    }
    Ok(plain
        .iter()
        .any(|line| !line.text.is_empty())
        .then_some(Lyrics {
            synced: false,
            lines: plain,
        }))
}

/// Sorts timed lines and joins lines that share a time, as `normalizeTimedLyrics` does.
pub fn normalize_timed(lines: Vec<LyricLine>) -> Lyrics {
    let mut sorted: Vec<(f64, String)> = lines
        .into_iter()
        .filter_map(|line| {
            line.time
                .filter(|t| t.is_finite())
                .map(|t| (t.max(0.0), line.text))
        })
        .collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut grouped: Vec<LyricLine> = Vec::new();
    for (time, text) in sorted {
        match grouped.last_mut() {
            Some(previous) if previous.time == Some(time) => {
                if !text.is_empty() && !previous.text.split('\n').any(|line| line == text) {
                    previous.text = if previous.text.is_empty() {
                        text
                    } else {
                        format!("{}\n{text}", previous.text)
                    };
                }
            }
            _ => grouped.push(LyricLine {
                time: Some(time),
                text,
            }),
        }
    }
    Lyrics {
        synced: true,
        lines: grouped,
    }
}

/// The last line that has started by `time`, if any.
pub fn active_index(lines: &[LyricLine], time: f64) -> Option<usize> {
    let started = lines.partition_point(|line| line.time.is_some_and(|t| t <= time));
    started.checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> Lyrics {
        parse_lyrics(text).ok().flatten().unwrap_or(Lyrics {
            synced: false,
            lines: Vec::new(),
        })
    }

    #[test]
    fn reads_stamps_offsets_and_repeats() {
        let lyrics = parsed(
            "[ar:Someone]\n[offset:+500]\n[00:01.50][00:10]Hello <00:02.00>there\n[00:03.5]Next",
        );
        assert!(lyrics.synced);
        let times: Vec<_> = lyrics.lines.iter().map(|l| l.time).collect();
        assert_eq!(times, vec![Some(1.0), Some(3.0), Some(9.5)]);
        assert_eq!(lyrics.lines[0].text, "Hello there");
        assert_eq!(lyrics.lines[2].text, "Hello there");
    }

    #[test]
    fn plain_text_skips_tags_and_same_time_lines_join() {
        let lyrics = parsed("[ti:Song]\nFirst line\n\nSecond");
        assert!(!lyrics.synced);
        assert_eq!(lyrics.lines.len(), 3);
        let joined = parsed("[00:05]One\n[00:05]Two\n[00:05]One");
        assert_eq!(joined.lines.len(), 1);
        assert_eq!(joined.lines[0].text, "One\nTwo");
        assert_eq!(parse_lyrics("  \n").ok().flatten(), None);
        assert_eq!(
            parse_lyrics("[00:12.3456]x")
                .ok()
                .flatten()
                .map(|l| l.synced),
            None
        );
    }

    #[test]
    fn finds_the_active_line() {
        let lyrics = parsed("[00:01]a\n[00:05]b");
        assert_eq!(active_index(&lyrics.lines, 0.5), None);
        assert_eq!(active_index(&lyrics.lines, 1.0), Some(0));
        assert_eq!(active_index(&lyrics.lines, 9.0), Some(1));
    }
}
