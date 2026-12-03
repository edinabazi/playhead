//! Text helpers that behave like the JavaScript functions the Node scanner relied on, so values
//! come out the same: `String.prototype.trim`, `parseInt`, `parseFloat` and the decoders of
//! `@borewit/text-codec`.

const REPLACEMENT: char = '\u{fffd}';

/// The characters `String.prototype.trim` removes.
pub fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{9}'..='\u{d}'
            | ' '
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

pub fn js_trim(value: &str) -> &str {
    value.trim_matches(is_js_whitespace)
}

/// `Number.parseInt(value, 10)`; NaN when there is no number.
pub fn js_parse_int(value: &str) -> f64 {
    let value = value.trim_start_matches(is_js_whitespace);
    let (negative, digits) = match value.as_bytes().first() {
        Some(b'-') => (true, &value[1..]),
        Some(b'+') => (false, &value[1..]),
        _ => (false, value),
    };
    let digits: &str = &digits[..digits.bytes().take_while(u8::is_ascii_digit).count()];
    if digits.is_empty() {
        return f64::NAN;
    }
    let number: f64 = digits.parse().unwrap_or(f64::NAN);
    if negative {
        -number
    } else {
        number
    }
}

/// `Number.parseFloat(value)`; NaN when there is no number.
pub fn js_parse_float(value: &str) -> f64 {
    let value = value.trim_start_matches(is_js_whitespace);
    let bytes = value.as_bytes();
    let mut end = 0;
    if matches!(bytes.first(), Some(b'-' | b'+')) {
        end = 1;
    }
    if value[end..].starts_with("Infinity") {
        return if bytes[0] == b'-' {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let integer_start = end;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    let mut digits = end - integer_start;
    if end < bytes.len() && bytes[end] == b'.' {
        let fraction_start = end + 1;
        let mut fraction_end = fraction_start;
        while fraction_end < bytes.len() && bytes[fraction_end].is_ascii_digit() {
            fraction_end += 1;
        }
        digits += fraction_end - fraction_start;
        if digits > 0 {
            end = fraction_end;
        }
    }
    if digits == 0 {
        return f64::NAN;
    }
    if end < bytes.len() && matches!(bytes[end], b'e' | b'E') {
        let mut exponent_end = end + 1;
        if matches!(bytes.get(exponent_end), Some(b'-' | b'+')) {
            exponent_end += 1;
        }
        let exponent_digits_start = exponent_end;
        while exponent_end < bytes.len() && bytes[exponent_end].is_ascii_digit() {
            exponent_end += 1;
        }
        if exponent_end > exponent_digits_start {
            end = exponent_end;
        }
    }
    let text = value[..end].trim_end_matches('.');
    let text = if text.ends_with(['-', '+']) || text.is_empty() {
        "0"
    } else {
        text
    };
    text.parse().unwrap_or(f64::NAN)
}

/// Text encodings of ID3v2 frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Latin1,
    Utf16Le,
    Utf16Be,
    Utf8,
}

impl Encoding {
    pub fn from_id3(byte: u8) -> Encoding {
        match byte {
            0 => Encoding::Latin1,
            1 => Encoding::Utf16Le,
            2 => Encoding::Utf16Be,
            _ => Encoding::Utf8,
        }
    }

    pub fn null_length(self) -> usize {
        match self {
            Encoding::Utf16Le | Encoding::Utf16Be => 2,
            _ => 1,
        }
    }
}

/// music-metadata's `decodeString`, including its handling of byte order marks. `None` where it
/// threw: UTF-16 text with an odd number of bytes after a big-endian mark.
pub fn decode_string(bytes: &[u8], encoding: Encoding) -> Option<String> {
    if bytes.len() >= 2 && bytes[0] == 0xff && bytes[1] == 0xfe {
        return decode_string(&bytes[2..], encoding);
    }
    if encoding == Encoding::Utf16Le && bytes.len() >= 2 && bytes[0] == 0xfe && bytes[1] == 0xff {
        if !bytes.len().is_multiple_of(2) {
            return None;
        }
        return decode_string(&swap_bytes(bytes), encoding);
    }
    match encoding {
        Encoding::Utf16Be => {
            if !bytes.len().is_multiple_of(2) {
                return None;
            }
            Some(decode_utf16le(&swap_bytes(bytes)))
        }
        Encoding::Utf16Le => Some(decode_utf16le(bytes)),
        Encoding::Latin1 => Some(decode_latin1(bytes)),
        Encoding::Utf8 => Some(decode_utf8(bytes)),
    }
}

fn swap_bytes(bytes: &[u8]) -> Vec<u8> {
    let mut swapped = bytes.to_vec();
    for pair in swapped.as_chunks_mut::<2>().0 {
        pair.swap(0, 1);
    }
    swapped
}

pub fn decode_latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| char::from(*byte)).collect()
}

/// `TextDecoder("utf-8")`: drops a leading byte order mark and replaces invalid bytes.
pub fn decode_utf8(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    String::from_utf8_lossy(bytes).into_owned()
}

/// The ASCII decoder of `@borewit/text-codec`, which keeps the low seven bits of each byte.
pub fn decode_ascii(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| char::from(byte & 0x7f)).collect()
}

pub fn decode_windows1252(bytes: &[u8]) -> String {
    const EXTRA: [(u8, char); 27] = [
        (0x80, '€'),
        (0x82, '‚'),
        (0x83, 'ƒ'),
        (0x84, '„'),
        (0x85, '…'),
        (0x86, '†'),
        (0x87, '‡'),
        (0x88, 'ˆ'),
        (0x89, '‰'),
        (0x8a, 'Š'),
        (0x8b, '‹'),
        (0x8c, 'Œ'),
        (0x8e, 'Ž'),
        (0x91, '‘'),
        (0x92, '’'),
        (0x93, '“'),
        (0x94, '”'),
        (0x95, '•'),
        (0x96, '–'),
        (0x97, '—'),
        (0x98, '˜'),
        (0x99, '™'),
        (0x9a, 'š'),
        (0x9b, '›'),
        (0x9c, 'œ'),
        (0x9e, 'ž'),
        (0x9f, 'Ÿ'),
    ];
    bytes
        .iter()
        .map(|byte| {
            EXTRA
                .iter()
                .find(|(code, _)| code == byte)
                .map(|(_, c)| *c)
                .unwrap_or(char::from(*byte))
        })
        .collect()
}

pub fn decode_utf16le(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i + 1 < bytes.len() {
        let unit = u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        i += 2;
        if (0xd800..=0xdbff).contains(&unit) {
            if i + 1 < bytes.len() {
                let low = u16::from_le_bytes([bytes[i], bytes[i + 1]]);
                if (0xdc00..=0xdfff).contains(&low) {
                    let code =
                        0x10000 + ((u32::from(unit) - 0xd800) << 10) + (u32::from(low) - 0xdc00);
                    out.push(char::from_u32(code).unwrap_or(REPLACEMENT));
                    i += 2;
                } else {
                    out.push(REPLACEMENT);
                }
            } else {
                out.push(REPLACEMENT);
            }
            continue;
        }
        out.push(char::from_u32(u32::from(unit)).unwrap_or(REPLACEMENT));
    }
    if i < bytes.len() {
        out.push(REPLACEMENT);
    }
    out
}

/// Where a string terminator starts: a zero byte, or two on an even offset for UTF-16. The length
/// when there is none.
pub fn find_zero(bytes: &[u8], encoding: Encoding) -> usize {
    match encoding {
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let mut i = 0;
            while i + 1 < bytes.len() {
                if bytes[i] == 0 && bytes[i + 1] == 0 {
                    return i;
                }
                i += 2;
            }
            bytes.len()
        }
        _ => bytes
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(bytes.len()),
    }
}

pub fn trim_null_padding(value: &str) -> &str {
    value.trim_end_matches('\0')
}

/// `bytes[start..]`, empty when `start` is past the end, like `Uint8Array.subarray`.
pub fn tail(bytes: &[u8], start: usize) -> &[u8] {
    &bytes[start.min(bytes.len())..]
}

/// `atob`: standard base64, ASCII whitespace ignored. `None` where `atob` threw.
pub fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut symbols: Vec<u8> = text
        .bytes()
        .filter(|byte| !matches!(byte, b' ' | b'\t' | b'\n' | b'\x0c' | b'\r'))
        .collect();
    if symbols.len().is_multiple_of(4) {
        if symbols.ends_with(b"==") {
            symbols.truncate(symbols.len() - 2);
        } else if symbols.ends_with(b"=") {
            symbols.truncate(symbols.len() - 1);
        }
    }
    if symbols.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(symbols.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0;
    for symbol in symbols {
        let value = match symbol {
            b'A'..=b'Z' => symbol - b'A',
            b'a'..=b'z' => symbol - b'a' + 26,
            b'0'..=b'9' => symbol - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// The ID3v1 genre list music-metadata uses, also for numeric ID3v2 and MP4 genres.
pub const GENRES: [&str; 192] = [
    "Blues",
    "Classic Rock",
    "Country",
    "Dance",
    "Disco",
    "Funk",
    "Grunge",
    "Hip-Hop",
    "Jazz",
    "Metal",
    "New Age",
    "Oldies",
    "Other",
    "Pop",
    "R&B",
    "Rap",
    "Reggae",
    "Rock",
    "Techno",
    "Industrial",
    "Alternative",
    "Ska",
    "Death Metal",
    "Pranks",
    "Soundtrack",
    "Euro-Techno",
    "Ambient",
    "Trip-Hop",
    "Vocal",
    "Jazz+Funk",
    "Fusion",
    "Trance",
    "Classical",
    "Instrumental",
    "Acid",
    "House",
    "Game",
    "Sound Clip",
    "Gospel",
    "Noise",
    "Alt. Rock",
    "Bass",
    "Soul",
    "Punk",
    "Space",
    "Meditative",
    "Instrumental Pop",
    "Instrumental Rock",
    "Ethnic",
    "Gothic",
    "Darkwave",
    "Techno-Industrial",
    "Electronic",
    "Pop-Folk",
    "Eurodance",
    "Dream",
    "Southern Rock",
    "Comedy",
    "Cult",
    "Gangsta Rap",
    "Top 40",
    "Christian Rap",
    "Pop/Funk",
    "Jungle",
    "Native American",
    "Cabaret",
    "New Wave",
    "Psychedelic",
    "Rave",
    "Showtunes",
    "Trailer",
    "Lo-Fi",
    "Tribal",
    "Acid Punk",
    "Acid Jazz",
    "Polka",
    "Retro",
    "Musical",
    "Rock & Roll",
    "Hard Rock",
    "Folk",
    "Folk/Rock",
    "National Folk",
    "Swing",
    "Fast-Fusion",
    "Bebob",
    "Latin",
    "Revival",
    "Celtic",
    "Bluegrass",
    "Avantgarde",
    "Gothic Rock",
    "Progressive Rock",
    "Psychedelic Rock",
    "Symphonic Rock",
    "Slow Rock",
    "Big Band",
    "Chorus",
    "Easy Listening",
    "Acoustic",
    "Humour",
    "Speech",
    "Chanson",
    "Opera",
    "Chamber Music",
    "Sonata",
    "Symphony",
    "Booty Bass",
    "Primus",
    "Porn Groove",
    "Satire",
    "Slow Jam",
    "Club",
    "Tango",
    "Samba",
    "Folklore",
    "Ballad",
    "Power Ballad",
    "Rhythmic Soul",
    "Freestyle",
    "Duet",
    "Punk Rock",
    "Drum Solo",
    "A Cappella",
    "Euro-House",
    "Dance Hall",
    "Goa",
    "Drum & Bass",
    "Club-House",
    "Hardcore",
    "Terror",
    "Indie",
    "BritPop",
    "Negerpunk",
    "Polsk Punk",
    "Beat",
    "Christian Gangsta Rap",
    "Heavy Metal",
    "Black Metal",
    "Crossover",
    "Contemporary Christian",
    "Christian Rock",
    "Merengue",
    "Salsa",
    "Thrash Metal",
    "Anime",
    "JPop",
    "Synthpop",
    "Abstract",
    "Art Rock",
    "Baroque",
    "Bhangra",
    "Big Beat",
    "Breakbeat",
    "Chillout",
    "Downtempo",
    "Dub",
    "EBM",
    "Eclectic",
    "Electro",
    "Electroclash",
    "Emo",
    "Experimental",
    "Garage",
    "Global",
    "IDM",
    "Illbient",
    "Industro-Goth",
    "Jam Band",
    "Krautrock",
    "Leftfield",
    "Lounge",
    "Math Rock",
    "New Romantic",
    "Nu-Breakz",
    "Post-Punk",
    "Post-Rock",
    "Psytrance",
    "Shoegaze",
    "Space Rock",
    "Trop Rock",
    "World Music",
    "Neoclassical",
    "Audiobook",
    "Audio Theatre",
    "Neue Deutsche Welle",
    "Podcast",
    "Indie Rock",
    "G-Funk",
    "Dubstep",
    "Garage Rock",
    "Psybient",
];

pub fn genre_name(index: f64) -> Option<&'static str> {
    if index.is_nan() || index < 0.0 {
        return None;
    }
    GENRES.get(index as usize).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_parse_like_javascript() {
        assert_eq!(js_parse_int(" 2019-01-01"), 2019.0);
        assert_eq!(js_parse_int("-3x"), -3.0);
        assert!(js_parse_int("x3").is_nan());
        assert_eq!(js_parse_float("-7.54"), -7.54);
        assert_eq!(js_parse_float(".5e2x"), 50.0);
        assert_eq!(js_parse_float("+1."), 1.0);
        assert!(js_parse_float("db").is_nan());
    }

    #[test]
    fn utf16_with_marks_decodes_like_music_metadata() {
        let little = [0xff, 0xfe, b'H', 0, b'i', 0];
        assert_eq!(
            decode_string(&little, Encoding::Utf16Le).as_deref(),
            Some("Hi")
        );
        let big = [0xfe, 0xff, 0, b'H', 0, b'i'];
        assert_eq!(
            decode_string(&big, Encoding::Utf16Le).as_deref(),
            Some("Hi")
        );
        assert_eq!(decode_string(&[0, b'H', 0], Encoding::Utf16Be), None);
    }

    #[test]
    fn base64_decodes_like_atob() {
        assert_eq!(decode_base64("aGk=").as_deref(), Some(&b"hi"[..]));
        assert_eq!(decode_base64("aG k").as_deref(), Some(&b"hi"[..]));
        assert_eq!(decode_base64("a"), None);
    }
}
