//! `$XDG_RUNTIME_DIR/desktop-colors.toml`: the colours a Linux desktop shell offers to every app
//! (<https://github.com/skwir-org/skwir/blob/main/docs/desktop-colors.md>, version 1). The shell
//! writes the file when it starts and again whenever its colours change.

use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Deserialize;

const FILE_NAME: &str = "desktop-colors.toml";
/// The format's own limits.
const MAX_BYTES: u64 = 64 * 1024;
const MAX_NAME_CHARS: usize = 40;
const VERSION: i64 = 1;

pub type Rgb = [u8; 3];

/// The colours of one look. The format calls the first three required.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub background: Rgb,
    pub text: Rgb,
    pub accent: Rgb,
    pub chrome: Option<Rgb>,
    pub sidebar: Option<Rgb>,
    pub text_muted: Option<Rgb>,
    pub border: Option<Rgb>,
    pub accent_text: Option<Rgb>,
    pub error: Option<Rgb>,
}

/// What a desktop offers: its name, and at least one look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopColors {
    pub name: String,
    pub dark: Option<Look>,
    pub light: Option<Look>,
}

/// Where a desktop would write the file. `None` on macOS and Windows, or without a session.
pub fn path() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let folder = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    folder.is_absolute().then(|| folder.join(FILE_NAME))
}

/// The colours in the file at `path`, or `None` when there are none to read.
pub fn read(path: &Path) -> Option<DesktopColors> {
    // Opening anything but a file (a pipe) could wait forever.
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() as u64 <= MAX_BYTES).then(|| parse(&text))?
}

#[derive(Deserialize)]
struct File {
    version: i64,
    name: String,
    // Kept as values: one bad look or colour must not lose the others.
    dark: Option<toml::Value>,
    light: Option<toml::Value>,
}

fn parse(text: &str) -> Option<DesktopColors> {
    let file: File = toml::from_str(text).ok()?;
    let name = file.name.trim();
    if file.version != VERSION
        || name.is_empty()
        || name.chars().count() > MAX_NAME_CHARS
        || name.chars().any(char::is_control)
    {
        return None;
    }
    // A table that isn't the look it is named after is not read.
    let dark = file
        .dark
        .as_ref()
        .and_then(look)
        .filter(|look| luminance(look.background) < luminance(look.text));
    let light = file
        .light
        .as_ref()
        .and_then(look)
        .filter(|look| luminance(look.background) > luminance(look.text));
    (dark.is_some() || light.is_some()).then(|| DesktopColors {
        name: name.to_string(),
        dark,
        light,
    })
}

fn look(table: &toml::Value) -> Option<Look> {
    let color = |key: &str| table.get(key)?.as_str().and_then(rgb);
    Some(Look {
        background: color("background")?,
        text: color("text")?,
        accent: color("accent")?,
        chrome: color("chrome"),
        sidebar: color("sidebar"),
        text_muted: color("text_muted"),
        border: color("border"),
        accent_text: color("accent_text"),
        error: color("error"),
    })
}

/// `#rrggbb`, or `#rrggbbaa` with its alpha ignored.
fn rgb(text: &str) -> Option<Rgb> {
    let digits = text.strip_prefix('#')?;
    if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// WCAG's relative luminance.
pub fn luminance([r, g, b]: Rgb) -> f32 {
    let linear = |channel: u8| {
        let c = f32::from(channel) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// WCAG's contrast ratio, from 1 to 21.
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r##"
version = 1
name = "Mandara"
later = "an optional key added later"

[dark]
background = "#16131a"
chrome = "#1D1A22"
text = "#e8e1ea"
accent = "#d4bbffcc"
error = "red"
terminal = ["#000000"]

[light]
background = "#fdf8fd"
text = "#1d1a20"
accent = "#6b4fa0"
"##;

    #[test]
    fn reads_both_looks_and_leaves_out_what_is_not_a_color() {
        let colors = parse(FILE).unwrap();
        assert_eq!(colors.name, "Mandara");
        let dark = colors.dark.unwrap();
        assert_eq!(dark.background, [0x16, 0x13, 0x1a]);
        assert_eq!(dark.chrome, Some([0x1d, 0x1a, 0x22]));
        assert_eq!(dark.accent, [0xd4, 0xbb, 0xff]);
        assert_eq!(dark.error, None);
        assert_eq!(dark.sidebar, None);
        assert_eq!(colors.light.unwrap().accent, [0x6b, 0x4f, 0xa0]);
    }

    #[test]
    fn a_file_it_cannot_use_is_not_read() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("not toml"), None);
        assert_eq!(parse(&FILE.replace("version = 1", "version = 2")), None);
        assert_eq!(parse(&FILE.replace("\"Mandara\"", "\" \"")), None);
        assert_eq!(parse(&FILE.replace("Mandara", &"x".repeat(41))), None);
        assert_eq!(parse(&FILE.replace("accent", "other")), None);
    }

    #[test]
    fn a_look_that_is_not_what_it_says_is_skipped() {
        let swapped = FILE
            .replace("[dark]", "[was_dark]")
            .replace("[light]", "[dark]");
        assert_eq!(parse(&swapped), None);
        let one_look = parse(&FILE.replace("\"#1d1a20\"", "\"nothing\"")).unwrap();
        assert!(one_look.dark.is_some() && one_look.light.is_none());
    }

    #[test]
    fn colors_are_six_or_eight_digits() {
        assert_eq!(rgb("#0a0B0c"), Some([10, 11, 12]));
        assert_eq!(rgb("#0a0b0cff"), Some([10, 11, 12]));
        for bad in ["0a0b0c", "#abc", "#0a0b0", "#0a0b0g", "#ééé", ""] {
            assert_eq!(rgb(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_only_a_small_regular_file() {
        let folder = std::env::temp_dir().join(format!("playhead-colors-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(FILE_NAME);
        assert_eq!(read(&path), None);
        assert_eq!(read(&folder), None);
        std::fs::write(&path, FILE).unwrap();
        assert!(read(&path).is_some());
        std::fs::write(&path, format!("{FILE}#{}", "x".repeat(64 * 1024))).unwrap();
        assert_eq!(read(&path), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn contrast_follows_wcag() {
        assert!((contrast([0; 3], [255; 3]) - 21.0).abs() < 0.01);
        assert!((contrast([90; 3], [90; 3]) - 1.0).abs() < 0.01);
    }
}
