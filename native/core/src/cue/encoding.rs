//! Text encoding detection for CUE sheets. Sheets from EAC, foobar2000 and older Japanese rippers
//! are often written in the system's legacy code page rather than UTF-8: Windows-1252 (Western),
//! Windows-1251 (Cyrillic) or Shift-JIS (Japanese).

use encoding_rs::{Encoding, SHIFT_JIS, UTF_16BE, UTF_16LE, WINDOWS_1251, WINDOWS_1252};

/// Decodes CUE sheet bytes: a BOM wins, then valid UTF-8, then the most plausible legacy code page.
pub(super) fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        return UTF_16LE.decode_without_bom_handling(rest).0.into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        return UTF_16BE.decode_without_bom_handling(rest).0.into_owned();
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    legacy_encoding(bytes)
        .decode_without_bom_handling(bytes)
        .0
        .into_owned()
}

/// Picks the legacy code page for non-UTF-8 bytes.
///
/// Western text has its few non-ASCII bytes inside words ("Café", "Motörhead"), next to ASCII
/// letters. Cyrillic and Japanese text has them in runs, next to each other. Among run-shaped
/// text, Shift-JIS must decode without errors into kana and kanji (Cyrillic bytes in Shift-JIS
/// land on half-width katakana, user-defined characters or invalid pairs), and Windows-1251 must
/// decode into Cyrillic letters.
fn legacy_encoding(bytes: &[u8]) -> &'static Encoding {
    let high: Vec<usize> = (0..bytes.len()).filter(|&i| bytes[i] >= 0x80).collect();
    if high.is_empty() {
        return WINDOWS_1252;
    }
    let is_letter = |i: Option<usize>| {
        i.and_then(|i| bytes.get(i))
            .is_some_and(u8::is_ascii_alphabetic)
    };
    let inside_words = high
        .iter()
        .filter(|&&i| is_letter(i.checked_sub(1)) || is_letter(Some(i + 1)))
        .count();
    if inside_words * 10 >= high.len() * 6 {
        return WINDOWS_1252;
    }
    if looks_japanese(bytes) {
        return SHIFT_JIS;
    }
    let (cyrillic, _) = WINDOWS_1251.decode_without_bom_handling(bytes);
    let non_ascii = cyrillic.chars().filter(|c| !c.is_ascii()).count();
    let letters = cyrillic
        .chars()
        .filter(|c| matches!(c, 'А'..='я' | 'Ё' | 'ё'))
        .count();
    if letters * 10 >= non_ascii * 8 {
        return WINDOWS_1251;
    }
    WINDOWS_1252
}

fn looks_japanese(bytes: &[u8]) -> bool {
    let Some(text) = SHIFT_JIS.decode_without_bom_handling_and_without_replacement(bytes) else {
        return false;
    };
    let mut japanese = 0;
    let mut other = 0;
    for c in text.chars().filter(|c| !c.is_ascii()) {
        match c {
            // Kana, CJK punctuation, kanji, full-width forms.
            '\u{3000}'..='\u{30FF}' | '\u{4E00}'..='\u{9FFF}' | '\u{FF01}'..='\u{FF5E}' => {
                japanese += 1
            }
            _ => other += 1,
        }
    }
    japanese > 0 && other * 10 <= japanese
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(encoding: &'static Encoding, text: &str) -> Vec<u8> {
        let (bytes, _, unmappable) = encoding.encode(text);
        assert!(
            !unmappable,
            "{text} is not representable in {}",
            encoding.name()
        );
        bytes.into_owned()
    }

    #[test]
    fn keeps_utf8_and_honours_byte_order_marks() {
        assert_eq!(decode("TITLE \"Café\"".as_bytes()), "TITLE \"Café\"");
        assert_eq!(
            decode("\u{feff}TITLE \"Кино\"".as_bytes()),
            "TITLE \"Кино\""
        );
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend("TITLE \"東京\"".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(decode(&utf16), "TITLE \"東京\"");
    }

    #[test]
    fn detects_western_cyrillic_and_japanese_code_pages() {
        let cases = [
            (WINDOWS_1252, "PERFORMER \"Motörhead\"\nTITLE \"Médaille d'or à Séville\""),
            (WINDOWS_1252, "TITLE \"Fête de la Musique\"\nPERFORMER \"Björk\""),
            (WINDOWS_1251, "PERFORMER \"Кино\"\nTITLE \"Группа крови\"\nTITLE \"Звезда по имени Солнце\""),
            (WINDOWS_1251, "PERFORMER \"ДДТ\"\nTITLE \"Что такое осень\""),
            (SHIFT_JIS, "PERFORMER \"椎名林檎\"\nTITLE \"無罪モラトリアム\"\nTITLE \"丸の内サディスティック\""),
            (SHIFT_JIS, "PERFORMER \"東京事変\"\nTITLE \"教育\""),
        ];
        for (encoding, text) in cases {
            let bytes = encode(encoding, text);
            assert_eq!(decode(&bytes), text, "{} text", encoding.name());
        }
    }
}
