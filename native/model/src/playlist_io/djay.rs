//! Algoriddim djay Pro library importer (hot cues from `MediaLibrary.db`).
//!
//! djay Pro stores track locations, title metadata, and user hot cues in a YapDatabase SQLite
//! file (`database2` table) whose `data` blobs use Algoriddim's binary TSAF object archive
//! format. File paths live either as `file://` URLs in `sourceURIs` or inside macOS `book`
//! bookmark blobs (`urlBookmarkData`).

use std::collections::HashMap;
use std::path::Path;

use playhead_core::djay::{read_djay_database, DjayRawDatabase};

use super::cues::ImportCue;
use super::{ImportTrack, ParsedImport};
use crate::actions::MAX_HOT_CUES;
use crate::playlist_format::PlaylistFormat;
use crate::records::MarkerColor;

const TSAF_MAGIC: &[u8; 4] = b"TSAF";
const MAX_DEPTH: usize = 64;

const TAG_END: u8 = 0x00;
const TAG_INT8_V2: u8 = 0x02;
const TAG_REF: u8 = 0x05;
const TAG_STR: u8 = 0x08;
const TAG_ARRAY_A: u8 = 0x0A;
const TAG_ARRAY_B: u8 = 0x0B;
const TAG_ARRAY_C: u8 = 0x0C;
const TAG_TRUE: u8 = 0x0D;
const TAG_FALSE: u8 = 0x0E;
const TAG_INT8: u8 = 0x0F;
const TAG_INT16: u8 = 0x10;
const TAG_INT32: u8 = 0x11;
const TAG_F32: u8 = 0x13;
const TAG_DATA: u8 = 0x15;
const TAG_OSET: u8 = 0x19;
const TAG_SET: u8 = 0x1A;
const TAG_URL: u8 = 0x21;
const TAG_OBJ: u8 = 0x2B;
const TAG_INT_ONE: u8 = 0x2D;
const TAG_INT_ZERO: u8 = 0x2E;
const TAG_F64: u8 = 0x30;

#[derive(Debug, Clone, PartialEq)]
enum TsafValue {
    Obj(TsafObj),
    Array(Vec<TsafValue>),
    Str(String),
    Url(String),
    Bytes(Vec<u8>),
    Int(u64),
    Float(f64),
    Bool(bool),
}

#[derive(Debug, Clone, PartialEq)]
struct TsafObj {
    classname: String,
    fields: Vec<(Option<String>, TsafValue)>,
}

impl TsafObj {
    fn get(&self, name: &str) -> Option<&TsafValue> {
        self.fields
            .iter()
            .find_map(|(k, v)| (k.as_deref() == Some(name)).then_some(v))
    }

    fn str(&self, name: &str) -> Option<&str> {
        match self.get(name)? {
            TsafValue::Str(s) | TsafValue::Url(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn int(&self, name: &str) -> Option<u64> {
        match self.get(name)? {
            TsafValue::Int(n) => Some(*n),
            _ => None,
        }
    }

    fn float(&self, name: &str) -> Option<f64> {
        match self.get(name)? {
            TsafValue::Float(f) => Some(*f),
            TsafValue::Int(n) => Some(*n as f64),
            _ => None,
        }
    }
}

struct TsafReader<'a> {
    buf: &'a [u8],
    pos: usize,
    strings: Vec<String>,
}

impl<'a> TsafReader<'a> {
    fn new(buf: &'a [u8]) -> Option<Self> {
        if buf.len() < 20 || &buf[..4] != TSAF_MAGIC {
            return None;
        }
        Some(Self {
            buf,
            pos: 20,
            strings: Vec::new(),
        })
    }

    fn align(&mut self, n: usize) -> Option<()> {
        let rem = self.pos % n;
        if rem != 0 {
            let pad = n - rem;
            if self.pos.checked_add(pad)? > self.buf.len() {
                return None;
            }
            self.pos += pad;
        }
        Some(())
    }

    fn u8(&mut self) -> Option<u8> {
        let b = *self.buf.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }

    fn u16(&mut self) -> Option<u16> {
        let slice = self.buf.get(self.pos..self.pos + 2)?;
        self.pos += 2;
        Some(u16::from_le_bytes([slice[0], slice[1]]))
    }

    fn u32(&mut self) -> Option<u32> {
        let slice = self.buf.get(self.pos..self.pos + 4)?;
        self.pos += 4;
        Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
    }

    fn f32(&mut self) -> Option<f32> {
        let slice = self.buf.get(self.pos..self.pos + 4)?;
        self.pos += 4;
        Some(f32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
    }

    fn f64(&mut self) -> Option<f64> {
        let slice = self.buf.get(self.pos..self.pos + 8)?;
        self.pos += 8;
        Some(f64::from_le_bytes([
            slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
        ]))
    }

    fn cstr(&mut self) -> Option<String> {
        let rest = self.buf.get(self.pos..)?;
        let nul = rest.iter().position(|&b| b == 0)?;
        let s = String::from_utf8_lossy(&rest[..nul]).into_owned();
        self.pos += nul + 1;
        Some(s)
    }

    fn string_token(&mut self) -> Option<String> {
        match self.u8()? {
            TAG_STR => {
                let s = self.cstr()?;
                self.strings.push(s.clone());
                Some(s)
            }
            TAG_REF => {
                let idx = usize::from(self.u8()?);
                self.strings.get(idx).cloned()
            }
            _ => None,
        }
    }

    fn value(&mut self, tag: u8, depth: usize) -> Option<TsafValue> {
        if depth > MAX_DEPTH {
            return None;
        }
        match tag {
            TAG_OBJ => {
                let classname = self.string_token()?;
                let mut fields = Vec::new();
                loop {
                    let vtag = self.u8()?;
                    if vtag == TAG_END {
                        return Some(TsafValue::Obj(TsafObj { classname, fields }));
                    }
                    let val = self.value(vtag, depth + 1)?;
                    let name = match self.buf.get(self.pos).copied() {
                        Some(TAG_STR | TAG_REF) => Some(self.string_token()?),
                        _ => None,
                    };
                    fields.push((name, val));
                }
            }
            TAG_ARRAY_A | TAG_ARRAY_B | TAG_ARRAY_C | TAG_OSET | TAG_SET => {
                self.align(4)?;
                let count = self.u32()? as usize;
                // Guard against corrupt counts exhausting memory.
                if count > self.buf.len().saturating_sub(self.pos) {
                    return None;
                }
                let mut items = Vec::with_capacity(count.min(256));
                for _ in 0..count {
                    let item_tag = self.u8()?;
                    items.push(self.value(item_tag, depth + 1)?);
                }
                Some(TsafValue::Array(items))
            }
            TAG_STR => {
                let s = self.cstr()?;
                self.strings.push(s.clone());
                Some(TsafValue::Str(s))
            }
            TAG_REF => {
                let idx = usize::from(self.u8()?);
                Some(TsafValue::Str(self.strings.get(idx)?.clone()))
            }
            TAG_F32 => {
                self.align(4)?;
                Some(TsafValue::Float(f64::from(self.f32()?)))
            }
            TAG_F64 => {
                self.align(8)?;
                Some(TsafValue::Float(self.f64()?))
            }
            TAG_INT8 | TAG_INT8_V2 => Some(TsafValue::Int(u64::from(self.u8()?))),
            TAG_INT16 => {
                self.align(2)?;
                Some(TsafValue::Int(u64::from(self.u16()?)))
            }
            TAG_INT32 => {
                self.align(4)?;
                Some(TsafValue::Int(u64::from(self.u32()?)))
            }
            TAG_DATA => {
                self.align(4)?;
                let len = self.u32()? as usize;
                let end = self.pos.checked_add(len)?;
                let bytes = self.buf.get(self.pos..end)?.to_vec();
                self.pos = end;
                self.align(4)?;
                Some(TsafValue::Bytes(bytes))
            }
            TAG_URL => {
                let url = self.string_token()?;
                if self.u8()? != TAG_END {
                    return None;
                }
                Some(TsafValue::Url(url))
            }
            TAG_TRUE => Some(TsafValue::Bool(true)),
            TAG_FALSE => Some(TsafValue::Bool(false)),
            TAG_INT_ZERO => Some(TsafValue::Int(0)),
            TAG_INT_ONE => Some(TsafValue::Int(1)),
            _ => None,
        }
    }
}

fn parse_tsaf_root(bytes: &[u8]) -> Option<TsafObj> {
    let mut reader = TsafReader::new(bytes)?;
    let root_tag = reader.u8()?;
    match reader.value(root_tag, 0)? {
        TsafValue::Obj(obj) => Some(obj),
        _ => None,
    }
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Extracts the POSIX path from a macOS `NSURL` bookmark blob (`book` header, key `0x1004`).
fn parse_macos_bookmark_path(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 52 || &bytes[..4] != b"book" {
        return None;
    }
    let data_offset = read_u32_le(bytes, 12)? as usize;
    let first_toc_rel = read_u32_le(bytes, data_offset)? as usize;
    let mut toc_pos = data_offset.checked_add(first_toc_rel)?;

    for _ in 0..16 {
        let magic = read_u32_le(bytes, toc_pos + 4)?;
        if magic != 0xFFFF_FFFE {
            return None;
        }
        let next_toc_rel = read_u32_le(bytes, toc_pos + 12)? as usize;
        let entry_count = read_u32_le(bytes, toc_pos + 16)? as usize;
        let entries_start = toc_pos.checked_add(20)?;

        for i in 0..entry_count {
            let entry = entries_start.checked_add(i.checked_mul(12)?)?;
            let key = read_u32_le(bytes, entry)?;
            let val_rel = read_u32_le(bytes, entry + 4)? as usize;
            if key != 0x1004 {
                continue;
            }
            let rec_pos = data_offset.checked_add(val_rel)?;
            let rec_len = read_u32_le(bytes, rec_pos)? as usize;
            let rec_type = read_u32_le(bytes, rec_pos + 4)?;
            // `0x0601` = array of offsets to path component strings.
            if (rec_type & 0xFFFF) != 0x0601 {
                continue;
            }
            let count = rec_len / 4;
            if count == 0 {
                continue;
            }
            let mut parts = Vec::with_capacity(count);
            for j in 0..count {
                let item_rel = read_u32_le(bytes, rec_pos + 8 + j * 4)? as usize;
                let str_pos = data_offset.checked_add(item_rel)?;
                let str_len = read_u32_le(bytes, str_pos)? as usize;
                let str_type = read_u32_le(bytes, str_pos + 4)?;
                if (str_type & 0xFFFF) != 0x0101 {
                    return None;
                }
                let raw = bytes.get(str_pos + 8..str_pos + 8 + str_len)?;
                let part = std::str::from_utf8(raw).ok()?;
                parts.push(part);
            }
            if !parts.is_empty() {
                return Some(format!("/{}", parts.join("/")));
            }
        }

        if next_toc_rel == 0 {
            break;
        }
        toc_pos = data_offset.checked_add(next_toc_rel)?;
    }
    None
}

fn file_url_to_path(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw).ok()?;
    if url.scheme() != "file" {
        return None;
    }
    url.to_file_path()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}

#[derive(Default)]
struct TrackMeta {
    path: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    duration: Option<f64>,
}

fn fill_title_id(meta: &mut TrackMeta, obj: &TsafObj) {
    if meta.title.is_none() {
        meta.title = obj
            .str("title")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
    }
    if meta.artist.is_none() {
        meta.artist = obj
            .str("artist")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
    }
    if meta.album.is_none() {
        meta.album = obj
            .str("album")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
    }
    if meta.duration.is_none() {
        meta.duration = obj.float("duration").filter(|d| d.is_finite() && *d > 0.0);
    }
}

fn fill_embedded_title_ids(meta: &mut TrackMeta, parent: &TsafObj) {
    if let Some(TsafValue::Array(items)) = parent.get("titleIDs") {
        for item in items {
            if let TsafValue::Obj(tid) = item {
                fill_title_id(meta, tid);
            }
        }
    }
}

fn extract_location_path(obj: &TsafObj) -> Option<String> {
    if let Some(TsafValue::Array(uris)) = obj.get("sourceURIs") {
        for item in uris {
            let raw = match item {
                TsafValue::Url(s) | TsafValue::Str(s) => Some(s.as_str()),
                _ => None,
            };
            if let Some(path) = raw.and_then(file_url_to_path) {
                return Some(path);
            }
        }
    }
    if let Some(TsafValue::Bytes(bookmark)) = obj.get("urlBookmarkData") {
        if let Some(path) = parse_macos_bookmark_path(bookmark) {
            return Some(path);
        }
    }
    None
}

fn djay_color(index: u64) -> Option<MarkerColor> {
    match index {
        0 => Some(MarkerColor::Red),
        1 => Some(MarkerColor::Orange),
        2 => Some(MarkerColor::Yellow),
        3 => Some(MarkerColor::Green),
        4 => Some(MarkerColor::Cyan),
        5 => Some(MarkerColor::Blue),
        6 => Some(MarkerColor::Purple),
        7 => Some(MarkerColor::Pink),
        _ => None,
    }
}

fn extract_cues(user_data: &TsafObj) -> Vec<ImportCue> {
    let Some(TsafValue::Array(items)) = user_data.get("cuePoints") else {
        return Vec::new();
    };
    let mut cues: Vec<ImportCue> = Vec::new();
    for item in items {
        let TsafValue::Obj(cp) = item else { continue };
        let Some(number) = cp.int("number") else {
            continue;
        };
        // djay stores the pad number itself, including gaps between assigned pads.
        if !(1..=u64::from(MAX_HOT_CUES)).contains(&number) {
            continue;
        }
        let slot = number as u8;
        if cues.iter().any(|existing| existing.slot == slot) {
            continue;
        }
        let Some(time) = cp.float("time").filter(|t| t.is_finite() && *t >= 0.0) else {
            continue;
        };
        let label = cp
            .str("comment")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let color = cp.int("colorIndex").and_then(djay_color);
        cues.push(ImportCue {
            slot,
            time,
            label,
            color,
        });
    }
    cues.sort_by_key(|cue| cue.slot);
    cues
}

/// Converts raw djay Pro YapDatabase rows into a `ParsedImport` holding every cued track.
pub fn parse_raw_djay_database(raw: &DjayRawDatabase) -> ParsedImport {
    let mut metas: HashMap<&str, TrackMeta> = HashMap::new();

    for (key, bytes) in &raw.locations {
        let Some(root) = parse_tsaf_root(bytes) else {
            continue;
        };
        let entry = metas.entry(key.as_str()).or_default();
        if entry.path.is_none() {
            entry.path = extract_location_path(&root);
        }
        fill_embedded_title_ids(entry, &root);
    }

    for (key, bytes) in &raw.title_ids {
        let Some(root) = parse_tsaf_root(bytes) else {
            continue;
        };
        let entry = metas.entry(key.as_str()).or_default();
        fill_title_id(entry, &root);
    }

    let mut cued = Vec::new();
    for (key, bytes) in &raw.user_data {
        let Some(root) = parse_tsaf_root(bytes) else {
            continue;
        };
        let cues = extract_cues(&root);
        if cues.is_empty() {
            continue;
        }
        let mut meta = metas.remove(key.as_str()).unwrap_or_default();
        fill_embedded_title_ids(&mut meta, &root);
        if meta.path.is_none() && meta.title.is_none() && meta.artist.is_none() {
            continue;
        }
        cued.push(
            ImportTrack {
                path: meta.path,
                title: meta.title,
                artist: meta.artist,
                album: meta.album,
                duration: meta.duration,
                bpm: None,
                cues,
            }
            .compact(),
        );
    }

    ParsedImport {
        format: PlaylistFormat::DjayPro,
        playlists: Vec::new(),
        cued,
    }
}

/// Opens a djay Pro `MediaLibrary.db` (or `.djayMediaLibrary` package) read-only and extracts
/// every track with saved hot cues.
pub fn parse_djay_library(path: &Path) -> Result<ParsedImport, String> {
    let raw = read_djay_database(path)?;
    Ok(parse_raw_djay_database(&raw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playlist_io::import_playlists;
    use crate::records::LibraryTrack;
    use crate::shell::LibraryShell;

    /// Minimal TSAF encoder for constructing realistic test blobs.
    struct TsafWriter {
        out: Vec<u8>,
        strings: HashMap<String, u8>,
        containers: u64,
    }

    impl TsafWriter {
        fn new() -> Self {
            Self {
                out: vec![0u8; 20],
                strings: HashMap::new(),
                containers: 0,
            }
        }

        fn align(&mut self, n: usize) {
            while !self.out.len().is_multiple_of(n) {
                self.out.push(0);
            }
        }

        fn write_str_token(&mut self, s: &str) {
            if let Some(&idx) = self.strings.get(s) {
                self.out.push(TAG_REF);
                self.out.push(idx);
            } else {
                let idx = self.strings.len() as u8;
                self.strings.insert(s.to_string(), idx);
                self.out.push(TAG_STR);
                self.out.extend_from_slice(s.as_bytes());
                self.out.push(0);
            }
        }

        fn write_value(&mut self, value: &TsafValue) {
            match value {
                TsafValue::Obj(obj) => {
                    self.containers += 1;
                    self.out.push(TAG_OBJ);
                    self.write_str_token(&obj.classname);
                    for (name, val) in &obj.fields {
                        self.write_value(val);
                        if let Some(name) = name {
                            self.write_str_token(name);
                        }
                    }
                    self.out.push(TAG_END);
                }
                TsafValue::Array(items) => {
                    self.containers += 1;
                    self.out.push(TAG_ARRAY_A);
                    self.align(4);
                    self.out
                        .extend_from_slice(&(items.len() as u32).to_le_bytes());
                    for item in items {
                        self.write_value(item);
                    }
                }
                TsafValue::Str(s) => self.write_str_token(s),
                TsafValue::Url(u) => {
                    self.out.push(TAG_URL);
                    self.write_str_token(u);
                    self.out.push(TAG_END);
                }
                TsafValue::Bytes(b) => {
                    self.containers += 1;
                    self.out.push(TAG_DATA);
                    self.align(4);
                    self.out.extend_from_slice(&(b.len() as u32).to_le_bytes());
                    self.out.extend_from_slice(b);
                    self.align(4);
                }
                // Keep the wire values independent of the decoder's tag definitions.
                TsafValue::Int(0) => self.out.push(0x2E),
                TsafValue::Int(1) => self.out.push(0x2D),
                TsafValue::Int(n) => {
                    self.out.push(TAG_INT8);
                    self.out.push(*n as u8);
                }
                TsafValue::Float(f) => {
                    self.out.push(TAG_F32);
                    self.align(4);
                    self.out.extend_from_slice(&(*f as f32).to_le_bytes());
                }
                TsafValue::Bool(true) => self.out.push(TAG_TRUE),
                TsafValue::Bool(false) => self.out.push(TAG_FALSE),
            }
        }

        fn finish(mut self, root: &TsafObj) -> Vec<u8> {
            self.write_value(&TsafValue::Obj(root.clone()));
            self.out[..4].copy_from_slice(TSAF_MAGIC);
            self.out[4..6].copy_from_slice(&3u16.to_le_bytes());
            self.out[6..8].copy_from_slice(&3u16.to_le_bytes());
            self.out[8..16].copy_from_slice(&self.containers.to_le_bytes());
            self.out[16..20].copy_from_slice(&(self.strings.len() as u32).to_le_bytes());
            self.out
        }
    }

    fn build_macos_bookmark(components: &[&str]) -> Vec<u8> {
        // 48-byte `book` header, followed by data section at offset 48.
        let mut data = Vec::new();
        // Placeholder for first TOC offset (relative to data start).
        data.extend_from_slice(&0u32.to_le_bytes());
        let mut part_offsets = Vec::new();
        for part in components {
            part_offsets.push(data.len() as u32);
            data.extend_from_slice(&(part.len() as u32).to_le_bytes());
            data.extend_from_slice(&0x0101u32.to_le_bytes());
            data.extend_from_slice(part.as_bytes());
            while !data.len().is_multiple_of(4) {
                data.push(0);
            }
        }
        let array_offset = data.len() as u32;
        data.extend_from_slice(&((part_offsets.len() * 4) as u32).to_le_bytes());
        data.extend_from_slice(&0x0601u32.to_le_bytes());
        for off in part_offsets {
            data.extend_from_slice(&off.to_le_bytes());
        }
        let toc_offset = data.len() as u32;
        data[0..4].copy_from_slice(&toc_offset.to_le_bytes());
        // TOC: len, magic 0xfffffffe, flags, next=0, count=1, entry(key=0x1004, array_offset, 0)
        data.extend_from_slice(&32u32.to_le_bytes());
        data.extend_from_slice(&0xFFFF_FFFEu32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&0x1004u32.to_le_bytes());
        data.extend_from_slice(&array_offset.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());

        let mut blob = vec![0u8; 48];
        blob[0..4].copy_from_slice(b"book");
        blob[4..8].copy_from_slice(&((48 + data.len()) as u32).to_le_bytes());
        blob[12..16].copy_from_slice(&48u32.to_le_bytes());
        blob.extend_from_slice(&data);
        blob
    }

    #[test]
    fn parses_macos_bookmark_path() {
        let blob = build_macos_bookmark(&["Users", "dj", "Music", "Set Track.mp3"]);
        assert_eq!(
            parse_macos_bookmark_path(&blob).as_deref(),
            Some("/Users/dj/Music/Set Track.mp3")
        );
    }

    fn cue_obj(num: u64, time: f64, comment: &str, color: Option<u64>) -> TsafValue {
        let mut fields = vec![
            (Some("time".into()), TsafValue::Float(time)),
            (Some("endTime".into()), TsafValue::Float(-1.0)),
            (Some("comment".into()), TsafValue::Str(comment.into())),
            (Some("number".into()), TsafValue::Int(num)),
        ];
        if let Some(c) = color {
            fields.push((Some("colorIndex".into()), TsafValue::Int(c)));
        }
        TsafValue::Obj(TsafObj {
            classname: "ADCCuePoint".into(),
            fields,
        })
    }

    #[test]
    fn preserves_all_eight_djay_pad_numbers() {
        let pads = (1..=9)
            .rev()
            .map(|n| cue_obj(n, (n * 10) as f64, "", None))
            .collect();
        let data = TsafObj {
            classname: "ADCMediaItemUserData".into(),
            fields: vec![(Some("cuePoints".into()), TsafValue::Array(pads))],
        };
        let bytes = TsafWriter::new().finish(&data);
        let cues = extract_cues(&parse_tsaf_root(&bytes).unwrap());
        assert_eq!(
            cues.iter().map(|c| (c.slot, c.time)).collect::<Vec<_>>(),
            (1..=8)
                .map(|n| (n, f64::from(n) * 10.0))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn imports_djay_hot_cues_by_file_url_and_bookmark() {
        let loc_url = TsafObj {
            classname: "ADCMediaItemLocation".into(),
            fields: vec![
                (Some("uuid".into()), TsafValue::Str("k1".into())),
                (
                    Some("sourceURIs".into()),
                    TsafValue::Array(vec![TsafValue::Url(
                        "file:///music/Track%20One.flac".into(),
                    )]),
                ),
            ],
        };
        let loc_bookmark = TsafObj {
            classname: "ADCMediaItemLocation".into(),
            fields: vec![
                (Some("uuid".into()), TsafValue::Str("k2".into())),
                (
                    Some("sourceURIs".into()),
                    TsafValue::Array(vec![TsafValue::Url("com.apple.iTunes:12345".into())]),
                ),
                (
                    Some("urlBookmarkData".into()),
                    TsafValue::Bytes(build_macos_bookmark(&["music", "Track Two.mp3"])),
                ),
            ],
        };
        let user_1 = TsafObj {
            classname: "ADCMediaItemUserData".into(),
            fields: vec![
                (Some("uuid".into()), TsafValue::Str("k1".into())),
                (
                    Some("cuePoints".into()),
                    TsafValue::Array(vec![
                        cue_obj(1, 1.25, "Intro", Some(5)),
                        cue_obj(2, 32.5, "Drop", Some(0)),
                        cue_obj(4, 96.0, "Outro", None),
                    ]),
                ),
            ],
        };
        let user_2 = TsafObj {
            classname: "ADCMediaItemUserData".into(),
            fields: vec![
                (Some("uuid".into()), TsafValue::Str("k2".into())),
                (
                    Some("cuePoints".into()),
                    TsafValue::Array(vec![cue_obj(3, 16.0, "Vocal", Some(2))]),
                ),
            ],
        };

        let raw = DjayRawDatabase {
            locations: vec![
                ("k1".into(), TsafWriter::new().finish(&loc_url)),
                ("k2".into(), TsafWriter::new().finish(&loc_bookmark)),
            ],
            title_ids: Vec::new(),
            user_data: vec![
                ("k1".into(), TsafWriter::new().finish(&user_1)),
                ("k2".into(), TsafWriter::new().finish(&user_2)),
            ],
        };

        let parsed = parse_raw_djay_database(&raw);
        assert_eq!(parsed.format, PlaylistFormat::DjayPro);
        assert_eq!(parsed.cued.len(), 2);

        let library = vec![
            LibraryTrack {
                id: "t1".into(),
                path: "/music/Track One.flac".into(),
                file_name: "Track One.flac".into(),
                title: "Track One".into(),
                artist: "DJ".into(),
                duration: 240.0,
                ..Default::default()
            },
            LibraryTrack {
                id: "t2".into(),
                path: "/music/Track Two.mp3".into(),
                file_name: "Track Two.mp3".into(),
                title: "Track Two".into(),
                artist: "DJ".into(),
                duration: 200.0,
                ..Default::default()
            },
        ];

        let mut shell = LibraryShell::default();
        let (_, outcome) = import_playlists(&mut shell, &parsed, &library);
        assert_eq!(outcome.cues, 4);
        assert_eq!(outcome.cued_tracks, 2);

        let t1_markers = shell.track_markers.get("t1").unwrap();
        assert_eq!(t1_markers.len(), 3);
        assert_eq!(t1_markers[0].slot, Some(1));
        assert_eq!(t1_markers[0].label, "Intro");
        assert_eq!(t1_markers[0].color, Some(MarkerColor::Blue));
        assert!((t1_markers[0].time - 1.25).abs() < 1e-4);
        assert_eq!(t1_markers[1].slot, Some(2));
        assert_eq!(t1_markers[1].label, "Drop");
        assert_eq!(t1_markers[1].color, Some(MarkerColor::Red));
        assert_eq!(t1_markers[2].slot, Some(4));
        assert_eq!(t1_markers[2].label, "Outro");

        let t2_markers = shell.track_markers.get("t2").unwrap();
        assert_eq!(t2_markers.len(), 1);
        assert_eq!(t2_markers[0].slot, Some(3));
        assert_eq!(t2_markers[0].label, "Vocal");
        assert_eq!(t2_markers[0].color, Some(MarkerColor::Yellow));
    }
}
