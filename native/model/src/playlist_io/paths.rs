//! Paths as playlist files write them (`parsePathValue` and Node's path helpers).

use std::path::{Component, Path, PathBuf, MAIN_SEPARATOR_STR};

pub(super) fn stem(file: &Path) -> String {
    file.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Node's `path.resolve`/`join` clean-up: drops `.` and folds `..`.
pub(super) fn normalize(path: &Path) -> String {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out.to_string_lossy().into_owned()
}

fn percent_decode(value: &str) -> String {
    let hex = |byte: u8| (byte as char).to_digit(16);
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                out.push((high * 16 + low) as u8);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn is_windows_drive(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

/// `parsePathValue`: a `file:` URL or a path, made absolute against `base` when relative.
pub(super) fn path_value(value: &str, base: Option<&Path>) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed
        .get(..5)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
    {
        let after = &trimmed[5..];
        let rest = match after.strip_prefix("//") {
            Some(rest) => match rest.get(..9) {
                Some(host) if host.eq_ignore_ascii_case("localhost") => &rest[9..],
                _ => rest,
            },
            None => after,
        };
        return percent_decode(rest);
    }
    let normalized = trimmed.replace('\\', MAIN_SEPARATOR_STR);
    let absolute = Path::new(&normalized).is_absolute() || is_windows_drive(trimmed);
    match base {
        Some(base) if !absolute => normalize(&base.join(&normalized)),
        _ => normalized,
    }
}
