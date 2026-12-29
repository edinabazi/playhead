//! Library backups (`library:export-backup` and `library:import-backup` in `library-ipc.ts`): the
//! whole `LibraryState` as one JSON file, tracks included, written like `JSON.stringify(state,
//! null, 2)` with a trailing newline.

use serde_json::Value;

use crate::error::Result;
use crate::shell::{LibraryShell, ShellKey};

const SHELL_KEYS: [ShellKey; 9] = [
    ShellKey::Folders,
    ShellKey::Playlists,
    ShellKey::Tags,
    ShellKey::FavoriteTrackIds,
    ShellKey::TrackMarkers,
    ShellKey::SmartPlaylists,
    ShellKey::TrackKeys,
    ShellKey::SelectedSource,
    ShellKey::Settings,
];

/// Electron's save dialog default.
pub const FILE_NAME: &str = "playhead-library-backup.json";

/// Re-indents compact JSON as `JSON.stringify(value, null, 2)` does, leaving every string and
/// number exactly as written.
pub fn pretty(compact: &str) -> String {
    let mut out = String::with_capacity(compact.len() + compact.len() / 4);
    let mut depth = 0usize;
    let mut chars = compact.chars().peekable();
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        for _ in 0..depth {
            out.push_str("  ");
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                out.push('"');
                while let Some(s) = chars.next() {
                    out.push(s);
                    match s {
                        '\\' => {
                            if let Some(escaped) = chars.next() {
                                out.push(escaped);
                            }
                        }
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '{' | '[' => {
                let close = if c == '{' { '}' } else { ']' };
                out.push(c);
                if chars.peek() == Some(&close) {
                    out.push(close);
                    chars.next();
                } else {
                    depth += 1;
                    newline(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                newline(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(',');
                newline(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    out.push('\n');
    out
}

/// A parsed backup, normalised like `normalizeLibraryState`: missing keys become empty and the
/// settings get their defaults. Tracks keep their JSON as written.
pub struct ImportedBackup {
    pub shell: LibraryShell,
    pub tracks: Vec<(String, String)>,
}

pub fn parse(text: &str) -> Result<ImportedBackup> {
    parse_value(serde_json::from_str(text)?)
}

pub(crate) fn parse_value(mut value: Value) -> Result<ImportedBackup> {
    let tracks = match value.get_mut("tracks").map(Value::take) {
        Some(Value::Object(map)) => map
            .into_iter()
            .map(|(id, track)| Ok((id, serde_json::to_string(&track)?)))
            .collect::<Result<Vec<_>>>()?,
        _ => Vec::new(),
    };
    let shell: LibraryShell = serde_json::from_value(value)?;
    Ok(ImportedBackup { shell, tracks })
}

impl ImportedBackup {
    /// A backup, maybe from another computer, never turns usage data on where it is off.
    pub fn keep_usage_data_off(&mut self, current: &LibraryShell) {
        self.shell.settings.telemetry.enabled &= current.settings.telemetry.enabled;
    }

    /// `(key, JSON)` for every state key, to replace what the database holds.
    pub fn state(&self) -> Result<Vec<(String, String)>> {
        SHELL_KEYS
            .iter()
            .map(|key| Ok((key.as_str().to_string(), self.shell.key_json(*key)?)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_matches_json_stringify_with_two_spaces() {
        let compact = r#"{"tracks":{},"a":[1,2.50,{"b":"x\"y,{:}"}],"e":[],"n":null}"#;
        let expected = "{\n  \"tracks\": {},\n  \"a\": [\n    1,\n    2.50,\n    {\n      \"b\": \"x\\\"y,{:}\"\n    }\n  ],\n  \"e\": [],\n  \"n\": null\n}\n";
        assert_eq!(pretty(compact), expected);
    }

    #[test]
    fn a_backup_never_turns_usage_data_on() {
        for (saved, current, expected) in [
            (true, false, false),
            (false, true, false),
            (false, false, false),
            (true, true, true),
        ] {
            let mut backup = parse("{}").unwrap();
            backup.shell.settings.telemetry.enabled = saved;
            let mut shell = LibraryShell::default();
            shell.settings.telemetry.enabled = current;
            backup.keep_usage_data_off(&shell);
            assert_eq!(backup.shell.settings.telemetry.enabled, expected);
        }
    }

    #[test]
    fn parse_fills_missing_keys_and_keeps_tracks() {
        let backup =
            parse(r#"{"tracks":{"t1":{"id":"t1","path":"/a.mp3","title":"A"}},"playlists":[]}"#)
                .unwrap();
        assert_eq!(backup.tracks.len(), 1);
        assert_eq!(backup.tracks[0].0, "t1");
        assert!(backup.shell.folders.is_empty());
        assert_eq!(backup.state().unwrap().len(), 9);
    }
}
