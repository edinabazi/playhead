//! Track and folder ids, and artwork URLs, matching `ids.ts` and the scanner.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const ARTWORK_PREFIX: &str = "playhead-artwork://image/";

/// Node's `Buffer.from(value).toString("base64url")`: URL-safe, no padding.
pub fn base64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        let chars = chunk.len() + 1;
        for i in 0..chars {
            out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

pub fn base64url_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0;
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        buffer = buffer << 6 | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits & 0xff) as u8);
        }
    }
    Some(out)
}

/// The id the library gives a file or folder path.
pub fn make_id(path: &str) -> String {
    base64url(path.as_bytes())
}

pub fn artwork_src(path: &str) -> String {
    format!("{ARTWORK_PREFIX}{}", base64url(path.as_bytes()))
}

/// The file behind a `playhead-artwork://` URL, or the value itself when it is a plain path.
pub fn artwork_file(src: &str) -> Option<String> {
    if let Some(encoded) = src.strip_prefix(ARTWORK_PREFIX) {
        return String::from_utf8(base64url_decode(encoded)?).ok();
    }
    src.starts_with('/').then(|| src.to_string())
}

/// File name without extension, with `_`/`-` runs turned into spaces.
pub fn clean_title(path: &str) -> String {
    let name = std::path::Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let replaced: String = name
        .chars()
        .map(|c| if c == '_' || c == '-' { ' ' } else { c })
        .collect();
    replaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_match_electron() {
        assert_eq!(
            make_id("/Users/edin/Music/jungle"),
            "L1VzZXJzL2VkaW4vTXVzaWMvanVuZ2xl"
        );
        let src = artwork_src("/a/b.png");
        assert_eq!(artwork_file(&src).as_deref(), Some("/a/b.png"));
        assert_eq!(clean_title("/m/My_Track--Name .mp3"), "My Track Name");
    }
}
