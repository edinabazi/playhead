//! Writing a playlist out (`buildPlaylistExportContent` and the export file name helpers).

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;

use super::cues::position_marks;
use super::xml::escape;
use super::PlaylistFileError;
use crate::playlist_format::PlaylistFormat;
use crate::records::{js_number, LibraryPlaylist, LibraryTrack, TrackMarker};

#[derive(Clone, Debug, PartialEq)]
pub struct ExportResult {
    pub content: String,
    pub exported: usize,
    /// SoundCloud tracks, and ids with no track behind them.
    pub skipped: usize,
}

fn clean_line(value: &str) -> String {
    value.replace(['\r', '\n'], " ").trim().to_string()
}

fn file_name_of(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
}

fn extinf_title(track: &LibraryTrack) -> String {
    let (title, artist) = (clean_line(&track.title), clean_line(&track.artist));
    match (artist.is_empty(), title.is_empty()) {
        (false, false) => format!("{artist} - {title}"),
        (true, false) => title,
        (false, true) => artist,
        (true, true) => file_name_of(&track.path).to_string(),
    }
}

fn extinf_duration(track: &LibraryTrack) -> i64 {
    if !track.duration.is_finite() || track.duration <= 0.0 {
        return -1;
    }
    track.duration.round() as i64
}

fn is_local(track: &LibraryTrack) -> bool {
    track.source.as_deref() != Some("soundcloud") && !track.path.starts_with("soundcloud:")
}

/// A number as JavaScript's `String(value)` writes it.
fn js(value: f64) -> String {
    format!("{value}")
}

/// `file://localhost` plus the path encoded as Node's `pathToFileURL` does: controls, spaces,
/// non-ASCII bytes and `"#%<>?\`{}` are escaped, everything else is kept.
fn file_url(path: &str) -> String {
    let mut encoded = String::new();
    for byte in path.bytes() {
        let encode = !(0x20..0x7f).contains(&byte) || b" \"#%<>?\\`{}".contains(&byte);
        if encode {
            encoded.push_str(&format!("%{byte:02X}"));
        } else {
            encoded.push(byte as char);
        }
    }
    format!("file://localhost{encoded}")
}

fn m3u(playlist: &LibraryPlaylist, tracks: &[&LibraryTrack]) -> ExportResult {
    let mut lines = vec![
        "#EXTM3U".to_string(),
        format!("#PLAYLIST:{}", clean_line(&playlist.name)),
    ];
    let mut exported = 0;
    for track in tracks.iter().filter(|track| is_local(track)) {
        lines.push(format!(
            "#EXTINF:{},{}",
            extinf_duration(track),
            extinf_title(track)
        ));
        lines.push(track.path.clone());
        exported += 1;
    }
    ExportResult {
        content: format!("{}\n", lines.join("\n")),
        exported,
        skipped: tracks.len() - exported,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PlayheadFile<'a> {
    schema: &'static str,
    schema_version: u32,
    exported_at: String,
    playlist: PlayheadPlaylist<'a>,
    tracks: Vec<PlayheadTrack<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PlayheadPlaylist<'a> {
    id: &'a str,
    name: &'a str,
    created_at: &'a str,
    updated_at: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PlayheadTrack<'a> {
    id: &'a str,
    path: &'a str,
    file_name: &'a str,
    title: &'a str,
    artist: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    album: Option<&'a str>,
    #[serde(serialize_with = "js_number::num")]
    duration: f64,
    #[serde(
        serialize_with = "js_number::opt",
        skip_serializing_if = "Option::is_none"
    )]
    bpm: Option<f64>,
    #[serde(
        serialize_with = "js_number::opt",
        skip_serializing_if = "Option::is_none"
    )]
    year: Option<f64>,
    #[serde(
        serialize_with = "js_number::opt",
        skip_serializing_if = "Option::is_none"
    )]
    track_number: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    audio_format: Option<&'a str>,
    #[serde(
        serialize_with = "js_number::opt",
        skip_serializing_if = "Option::is_none"
    )]
    sample_rate: Option<f64>,
    #[serde(
        serialize_with = "js_number::opt",
        skip_serializing_if = "Option::is_none"
    )]
    bit_rate: Option<f64>,
    source: &'a str,
}

fn playhead(playlist: &LibraryPlaylist, tracks: &[&LibraryTrack]) -> ExportResult {
    let file = PlayheadFile {
        schema: "playhead.playlist",
        schema_version: 1,
        exported_at: crate::actions::now_iso(),
        playlist: PlayheadPlaylist {
            id: &playlist.id,
            name: &playlist.name,
            created_at: &playlist.created_at,
            updated_at: &playlist.updated_at,
        },
        tracks: tracks
            .iter()
            .map(|track| PlayheadTrack {
                id: &track.id,
                path: &track.path,
                file_name: &track.file_name,
                title: &track.title,
                artist: &track.artist,
                album: track.album.as_deref(),
                duration: track.duration,
                bpm: track.bpm,
                year: track.year,
                track_number: track.track_number,
                audio_format: track.audio_format.as_deref(),
                sample_rate: track.sample_rate,
                bit_rate: track.bit_rate,
                source: track
                    .source
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("local"),
            })
            .collect(),
    };
    let content = serde_json::to_string_pretty(&file).unwrap_or_default();
    ExportResult {
        content: format!("{content}\n"),
        exported: tracks.len(),
        skipped: 0,
    }
}

/// Each track's markers, by track id.
pub type Markers = BTreeMap<String, Vec<TrackMarker>>;

fn rekordbox(
    playlist: &LibraryPlaylist,
    tracks: &[&LibraryTrack],
    markers: &Markers,
) -> ExportResult {
    let local: Vec<&&LibraryTrack> = tracks.iter().filter(|track| is_local(track)).collect();
    let entries: Vec<String> = local
        .iter()
        .enumerate()
        .map(|(index, track)| {
            let mut attrs = vec![
                format!("TrackID=\"{}\"", index + 1),
                format!("Name=\"{}\"", escape(&track.title)),
                format!("Artist=\"{}\"", escape(&track.artist)),
            ];
            if let Some(album) = track.album.as_deref().filter(|a| !a.is_empty()) {
                attrs.push(format!("Album=\"{}\"", escape(album)));
            }
            attrs.push(format!("TotalTime=\"{}\"", extinf_duration(track)));
            if let Some(bpm) = track.bpm.filter(|bpm| *bpm != 0.0) {
                attrs.push(format!("AverageBpm=\"{}\"", js(bpm)));
            }
            if let Some(kind) = track.audio_format.as_deref().filter(|k| !k.is_empty()) {
                attrs.push(format!("Kind=\"{}\"", escape(kind)));
            }
            attrs.push(format!("Location=\"{}\"", escape(&file_url(&track.path))));
            let marks = markers
                .get(&track.id)
                .map(|markers| position_marks(markers, "      "))
                .unwrap_or_default();
            if marks.is_empty() {
                format!("    <TRACK {} />", attrs.join(" "))
            } else {
                format!(
                    "    <TRACK {}>\n{}\n    </TRACK>",
                    attrs.join(" "),
                    marks.join("\n")
                )
            }
        })
        .collect();
    let keys: Vec<String> = (1..=local.len())
        .map(|key| format!("        <TRACK Key=\"{key}\" />"))
        .collect();
    let count = local.len();
    let content = [
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>".to_string(),
        "<DJ_PLAYLISTS Version=\"1.0.0\">".into(),
        "  <PRODUCT Name=\"Playhead\" Version=\"1.0\" Company=\"Playhead\" />".into(),
        format!("  <COLLECTION Entries=\"{count}\">"),
        entries.join("\n"),
        "  </COLLECTION>".into(),
        "  <PLAYLISTS>".into(),
        "    <NODE Type=\"0\" Name=\"ROOT\" Count=\"1\">".into(),
        format!(
            "      <NODE Name=\"{}\" Type=\"1\" KeyType=\"0\" Entries=\"{count}\">",
            escape(&playlist.name)
        ),
        keys.join("\n"),
        "      </NODE>".into(),
        "    </NODE>".into(),
        "  </PLAYLISTS>".into(),
        "</DJ_PLAYLISTS>".into(),
        String::new(),
    ]
    .join("\n");
    ExportResult {
        content,
        exported: count,
        skipped: tracks.len() - count,
    }
}

fn traktor(playlist: &LibraryPlaylist, tracks: &[&LibraryTrack]) -> ExportResult {
    let separator = std::path::MAIN_SEPARATOR;
    let local: Vec<&&LibraryTrack> = tracks.iter().filter(|track| is_local(track)).collect();
    let entries: Vec<String> = local
        .iter()
        .map(|track| {
            let path = Path::new(&track.path);
            let directory = path
                .parent()
                .map(|dir| dir.to_string_lossy().into_owned())
                .filter(|dir| !dir.is_empty())
                .unwrap_or_else(|| ".".into());
            let mut lines = vec![
                format!(
                    "    <ENTRY TITLE=\"{}\" ARTIST=\"{}\">",
                    escape(&track.title),
                    escape(&track.artist)
                ),
                format!(
                    "      <LOCATION DIR=\"{}\" FILE=\"{}\" VOLUME=\"\" />",
                    escape(&format!("{directory}{separator}")),
                    escape(file_name_of(&track.path))
                ),
            ];
            if let Some(album) = track.album.as_deref().filter(|a| !a.is_empty()) {
                lines.push(format!("      <ALBUM TITLE=\"{}\" />", escape(album)));
            }
            lines.push(format!(
                "      <INFO PLAYTIME=\"{}\" PLAYTIME_FLOAT=\"{}\" />",
                extinf_duration(track),
                js(track.duration)
            ));
            if let Some(bpm) = track.bpm.filter(|bpm| *bpm != 0.0) {
                lines.push(format!(
                    "      <TEMPO BPM=\"{}\" BPM_QUALITY=\"100\" />",
                    js(bpm)
                ));
            }
            lines.push("    </ENTRY>".into());
            lines.join("\n")
        })
        .collect();
    let keys: Vec<String> = local
        .iter()
        .map(|track| {
            format!(
                "            <ENTRY><PRIMARYKEY TYPE=\"TRACK\" KEY=\"{}\" /></ENTRY>",
                escape(&track.path)
            )
        })
        .collect();
    let count = local.len();
    let content = [
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>".to_string(),
        "<NML VERSION=\"24\">".into(),
        "  <HEAD COMPANY=\"Native Instruments\" PROGRAM=\"Traktor\" />".into(),
        "  <MUSICFOLDERS />".into(),
        format!("  <COLLECTION ENTRIES=\"{count}\">"),
        entries.join("\n"),
        "  </COLLECTION>".into(),
        "  <PLAYLISTS>".into(),
        "    <NODE TYPE=\"FOLDER\" NAME=\"$ROOT\">".into(),
        "      <SUBNODES COUNT=\"1\">".into(),
        format!(
            "        <NODE TYPE=\"PLAYLIST\" NAME=\"{}\">",
            escape(&playlist.name)
        ),
        format!("          <PLAYLIST ENTRIES=\"{count}\" TYPE=\"LIST\">"),
        keys.join("\n"),
        "          </PLAYLIST>".into(),
        "        </NODE>".into(),
        "      </SUBNODES>".into(),
        "    </NODE>".into(),
        "  </PLAYLISTS>".into(),
        "</NML>".into(),
        String::new(),
    ]
    .join("\n");
    ExportResult {
        content,
        exported: count,
        skipped: tracks.len() - count,
    }
}

/// Builds the file for `playlist`. `tracks` are the playlist's tracks that still exist; ids
/// with no track count as skipped. Fails when a DJ format would be empty, as Electron does.
pub fn build_export(
    playlist: &LibraryPlaylist,
    tracks: &[&LibraryTrack],
    format: PlaylistFormat,
    markers: &Markers,
) -> Result<ExportResult, PlaylistFileError> {
    let mut result = match format {
        PlaylistFormat::Playhead => playhead(playlist, tracks),
        PlaylistFormat::Rekordbox => rekordbox(playlist, tracks, markers),
        PlaylistFormat::Traktor => traktor(playlist, tracks),
        PlaylistFormat::M3u | PlaylistFormat::M3u8 => m3u(playlist, tracks),
        PlaylistFormat::SeratoCrate | PlaylistFormat::DjayPro => {
            return Err(PlaylistFileError::Unsupported)
        }
    };
    if result.exported == 0 && format != PlaylistFormat::Playhead {
        return Err(PlaylistFileError::NoLocalTracks);
    }
    result.skipped += playlist.track_ids.len().saturating_sub(tracks.len());
    Ok(result)
}

/// `getPlaylistExportDefaultPath`: the playlist's name made safe, plus the format's extension.
pub fn export_file_name(name: &str, format: PlaylistFormat) -> String {
    let replaced: String = name
        .trim()
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) { ' ' } else { c })
        .filter(|c| (*c as u32) >= 32)
        .collect();
    let collapsed = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let stem = if collapsed.is_empty() {
        "playlist".to_string()
    } else {
        collapsed
    };
    let extension = match format {
        PlaylistFormat::Playhead => "playhead-playlist.json",
        other => other.extension(),
    };
    format!("{stem}.{extension}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str, path: &str, title: &str, artist: &str) -> LibraryTrack {
        LibraryTrack {
            id: id.into(),
            path: path.into(),
            title: title.into(),
            artist: artist.into(),
            duration: 241.6,
            bpm: Some(174.0),
            ..LibraryTrack::default()
        }
    }

    fn playlist(ids: &[&str]) -> LibraryPlaylist {
        LibraryPlaylist {
            id: "p".into(),
            name: "Late \"Night\" Mix".into(),
            track_ids: ids.iter().map(|id| id.to_string()).collect(),
            ..LibraryPlaylist::default()
        }
    }

    #[test]
    fn m3u_skips_soundcloud_and_missing_tracks() {
        let local = track("a", "/m/Coco.flac", "Coco", "Alix Perez");
        let mut cloud = track("b", "soundcloud:1", "Cloud", "X");
        cloud.source = Some("soundcloud".into());
        let result = build_export(
            &playlist(&["a", "b", "gone"]),
            &[&local, &cloud],
            PlaylistFormat::M3u,
            &Markers::new(),
        )
        .expect("one local track");
        assert_eq!(
            result.content,
            "#EXTM3U\n#PLAYLIST:Late \"Night\" Mix\n#EXTINF:242,Alix Perez - Coco\n/m/Coco.flac\n"
        );
        assert_eq!((result.exported, result.skipped), (1, 2));
    }

    #[test]
    fn rekordbox_writes_escaped_names_and_file_urls() {
        let local = track("a", "/m/My Song.mp3", "Kick & Snare", "A");
        let none = Markers::new();
        let result = build_export(
            &playlist(&["a"]),
            &[&local],
            PlaylistFormat::Rekordbox,
            &none,
        )
        .expect("exports");
        assert!(result.content.contains(
            r#"<TRACK TrackID="1" Name="Kick &amp; Snare" Artist="A" TotalTime="242" AverageBpm="174" Location="file://localhost/m/My%20Song.mp3" />"#
        ));
        assert!(result
            .content
            .contains(r#"Name="Late &quot;Night&quot; Mix" Type="1""#));
    }

    #[test]
    fn empty_dj_exports_fail_and_names_are_cleaned() {
        assert_eq!(
            build_export(
                &playlist(&[]),
                &[],
                PlaylistFormat::Traktor,
                &Markers::new()
            ),
            Err(PlaylistFileError::NoLocalTracks)
        );
        assert!(build_export(
            &playlist(&[]),
            &[],
            PlaylistFormat::Playhead,
            &Markers::new()
        )
        .is_ok());
        assert_eq!(
            export_file_name(" a/b:c ", PlaylistFormat::Playhead),
            "a b c.playhead-playlist.json"
        );
        assert_eq!(
            export_file_name("??", PlaylistFormat::M3u8),
            "playlist.m3u8"
        );
    }
}
