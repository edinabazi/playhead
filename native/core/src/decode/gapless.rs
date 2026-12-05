//! Gapless information for MP4/M4A files, which Symphonia's MP4 demuxer does not apply: the
//! iTunes `iTunSMPB` tag (encoder delay, padding and valid sample count, written by iTunes,
//! Apple's encoders, and most AAC encoders that target them) and the audio track's edit list
//! (`elst`, the standard ISO way to skip the priming samples and cut the padding).

use std::io::{Read, Seek, SeekFrom};

/// Largest `moov` box read into memory (the sample tables of a very long file).
const MAX_MOOV_BYTES: u64 = 64 << 20;

/// What an MP4 file says about its encoder delay and padding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Mp4Gapless {
    /// From `iTunSMPB`, in samples at the codec's output rate.
    pub smpb: Option<Smpb>,
    /// The audio track's single non-empty edit, in the track's media timescale.
    pub edit: Option<Edit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Smpb {
    pub delay: u64,
    pub padding: u64,
    /// Valid samples after the delay (0 when the encoder left it out).
    pub valid: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Edit {
    /// First presented media timestamp.
    pub media_time: u64,
    /// Presented length, converted from the movie timescale to the media timescale.
    pub duration: u64,
}

/// True when `head` (the first bytes of a file) looks like an ISO base media file.
pub(super) fn is_mp4(head: &[u8]) -> bool {
    head.len() >= 8 && &head[4..8] == b"ftyp"
}

/// Reads the gapless information of the MP4 file in `reader`, or `None` when it has none.
pub(super) fn probe<R: Read + Seek>(reader: &mut R) -> Option<Mp4Gapless> {
    let moov = read_top_level_box(reader, b"moov")?;
    let info = parse_moov(&moov);
    (info.smpb.is_some() || info.edit.is_some()).then_some(info)
}

fn read_top_level_box<R: Read + Seek>(reader: &mut R, wanted: &[u8; 4]) -> Option<Vec<u8>> {
    let mut offset = 0u64;
    loop {
        reader.seek(SeekFrom::Start(offset)).ok()?;
        let mut header = [0u8; 8];
        reader.read_exact(&mut header).ok()?;
        let mut size = u64::from(u32::from_be_bytes(header[0..4].try_into().ok()?));
        let mut header_len = 8;
        if size == 1 {
            let mut large = [0u8; 8];
            reader.read_exact(&mut large).ok()?;
            size = u64::from_be_bytes(large);
            header_len = 16;
        }
        if &header[4..8] == wanted {
            let body_len = if size == 0 {
                let end = reader.seek(SeekFrom::End(0)).ok()?;
                reader.seek(SeekFrom::Start(offset + header_len)).ok()?;
                end.checked_sub(offset + header_len)?
            } else {
                size.checked_sub(header_len)?
            };
            if body_len > MAX_MOOV_BYTES {
                return None;
            }
            let mut body = vec![0u8; body_len as usize];
            reader.read_exact(&mut body).ok()?;
            return Some(body);
        }
        if size < header_len {
            return None;
        }
        offset = offset.checked_add(size)?;
    }
}

/// Iterates the child boxes in `data` as `(type, body)`.
fn boxes(data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut rest = data;
    std::iter::from_fn(move || {
        if rest.len() < 8 {
            return None;
        }
        let mut size = u32::from_be_bytes(rest[0..4].try_into().unwrap()) as usize;
        let mut header_len = 8;
        if size == 1 && rest.len() >= 16 {
            size = u64::from_be_bytes(rest[8..16].try_into().unwrap())
                .try_into()
                .ok()?;
            header_len = 16;
        } else if size == 0 {
            size = rest.len();
        }
        if size < header_len || size > rest.len() {
            return None;
        }
        let kind = &rest[4..8];
        let body = &rest[header_len..size];
        rest = &rest[size..];
        Some((kind, body))
    })
}

fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data).find(|(k, _)| k == kind).map(|(_, body)| body)
}

fn be_u32(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from(u32::from_be_bytes(
        data.get(at..at + 4)?.try_into().ok()?,
    )))
}

fn be_u64(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(data.get(at..at + 8)?.try_into().ok()?))
}

fn parse_moov(moov: &[u8]) -> Mp4Gapless {
    let movie_timescale = child(moov, b"mvhd").and_then(header_timescale);
    let edit = boxes(moov)
        .filter(|(kind, _)| *kind == b"trak")
        .find(|(_, trak)| is_sound_track(trak))
        .and_then(|(_, trak)| sound_track_edit(trak, movie_timescale?));
    let smpb = child(moov, b"udta")
        .and_then(|udta| child(udta, b"meta"))
        .and_then(|meta| child(meta_children(meta), b"ilst"))
        .and_then(find_itunsmpb);
    Mp4Gapless { smpb, edit }
}

/// Timescale of an `mvhd` or `mdhd` body.
fn header_timescale(body: &[u8]) -> Option<u64> {
    let at = if body.first() == Some(&1) { 20 } else { 12 };
    be_u32(body, at).filter(|&scale| scale > 0)
}

fn is_sound_track(trak: &[u8]) -> bool {
    child(trak, b"mdia")
        .and_then(|mdia| child(mdia, b"hdlr"))
        .and_then(|hdlr| hdlr.get(8..12))
        .is_some_and(|handler| handler == b"soun")
}

fn sound_track_edit(trak: &[u8], movie_timescale: u64) -> Option<Edit> {
    let media_timescale = child(trak, b"mdia")
        .and_then(|mdia| child(mdia, b"mdhd"))
        .and_then(header_timescale)?;
    let elst = child(trak, b"edts").and_then(|edts| child(edts, b"elst"))?;
    let edit = parse_elst(elst)?;
    let duration = (edit.0 as u128 * media_timescale as u128 / movie_timescale as u128) as u64;
    Some(Edit {
        media_time: edit.1,
        duration,
    })
}

/// The single non-empty edit of an `elst` body as `(duration in movie units, media time)`.
/// Empty edits (media time −1, a presentation delay) are skipped; lists with more than one real
/// edit describe an edited timeline, not gapless trimming, and are ignored.
fn parse_elst(body: &[u8]) -> Option<(u64, u64)> {
    let version = *body.first()?;
    let count = be_u32(body, 4)? as usize;
    let entry_len = if version == 1 { 20 } else { 12 };
    let mut found = None;
    for index in 0..count {
        let at = 8 + index * entry_len;
        let (duration, media_time) = if version == 1 {
            (be_u64(body, at)?, be_u64(body, at + 8)? as i64)
        } else {
            (
                be_u32(body, at)?,
                i64::from(be_u32(body, at + 4)? as u32 as i32),
            )
        };
        if media_time < 0 {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some((duration, media_time as u64));
    }
    found
}

/// `meta` is a full box in MP4 but a plain container in QuickTime files.
fn meta_children(meta: &[u8]) -> &[u8] {
    if meta.get(4..8) == Some(b"hdlr") {
        meta
    } else {
        meta.get(4..).unwrap_or_default()
    }
}

fn find_itunsmpb(ilst: &[u8]) -> Option<Smpb> {
    boxes(ilst)
        .filter(|(kind, _)| *kind == b"----")
        .find_map(|(_, tag)| {
            let name = child(tag, b"name")?.get(4..)?;
            if name != b"iTunSMPB" {
                return None;
            }
            let data = child(tag, b"data")?.get(8..)?;
            parse_itunsmpb(std::str::from_utf8(data).ok()?)
        })
}

/// Parses an `iTunSMPB` value: space-separated hex fields, of which the second is the encoder
/// delay, the third the padding and the fourth the valid sample count.
pub(super) fn parse_itunsmpb(value: &str) -> Option<Smpb> {
    let fields: Vec<u64> = value
        .split_whitespace()
        .map(|field| u64::from_str_radix(field, 16))
        .collect::<std::result::Result<_, _>>()
        .ok()?;
    let (delay, padding, valid) = (*fields.get(1)?, *fields.get(2)?, *fields.get(3)?);
    (delay > 0 || padding > 0 || valid > 0).then_some(Smpb {
        delay,
        padding,
        valid,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mp4_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    fn full(version: u8, body: &[u8]) -> Vec<u8> {
        let mut out = vec![version, 0, 0, 0];
        out.extend_from_slice(body);
        out
    }

    fn timescale_header(kind: &[u8; 4], timescale: u32) -> Vec<u8> {
        let mut body = vec![0u8; 8];
        body.extend_from_slice(&timescale.to_be_bytes());
        body.extend_from_slice(&0u32.to_be_bytes());
        mp4_box(kind, &full(0, &body))
    }

    fn file(smpb: Option<&str>, edits: &[(u32, i32)]) -> Vec<u8> {
        let mut elst = (edits.len() as u32).to_be_bytes().to_vec();
        for &(duration, media_time) in edits {
            elst.extend_from_slice(&duration.to_be_bytes());
            elst.extend_from_slice(&media_time.to_be_bytes());
            elst.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        }
        let mut hdlr = vec![0u8; 4];
        hdlr.extend_from_slice(b"soun");
        let mdia = [
            timescale_header(b"mdhd", 44_100),
            mp4_box(b"hdlr", &full(0, &hdlr)),
        ]
        .concat();
        let trak = [
            mp4_box(b"edts", &mp4_box(b"elst", &full(0, &elst))),
            mp4_box(b"mdia", &mdia),
        ]
        .concat();
        let mut moov = [timescale_header(b"mvhd", 1_000), mp4_box(b"trak", &trak)].concat();
        if let Some(value) = smpb {
            let tag = [
                mp4_box(b"mean", &full(0, b"com.apple.iTunes")),
                mp4_box(b"name", &full(0, b"iTunSMPB")),
                mp4_box(
                    b"data",
                    &[&[0, 0, 0, 1, 0, 0, 0, 0][..], value.as_bytes()].concat(),
                ),
            ]
            .concat();
            let ilst = mp4_box(b"ilst", &mp4_box(b"----", &tag));
            let meta = mp4_box(b"meta", &full(0, &ilst));
            moov.extend(mp4_box(b"udta", &meta));
        }
        [
            mp4_box(b"ftyp", b"M4A \0\0\0\0"),
            mp4_box(b"mdat", &[0u8; 32]),
            mp4_box(b"moov", &moov),
        ]
        .concat()
    }

    #[test]
    fn parses_itunsmpb_fields() {
        let value = " 00000000 00000840 000001CC 0000000000AC44A4 00000000 00000000";
        let smpb = parse_itunsmpb(value).unwrap();
        assert_eq!(
            smpb,
            Smpb {
                delay: 0x840,
                padding: 0x1CC,
                valid: 0xAC44A4
            }
        );
        assert_eq!(
            parse_itunsmpb(" 00000000 00000000 00000000 0000000000000000"),
            None
        );
        assert_eq!(parse_itunsmpb("garbage"), None);
    }

    #[test]
    fn reads_tag_and_edit_list_after_mdat() {
        let bytes = file(
            Some(" 00000000 00000840 00000100 0000000000010000"),
            &[(2_000, 2112)],
        );
        assert!(is_mp4(&bytes));
        let info = probe(&mut std::io::Cursor::new(bytes)).unwrap();
        assert_eq!(
            info.smpb,
            Some(Smpb {
                delay: 0x840,
                padding: 0x100,
                valid: 0x10000
            })
        );
        // 2000 ms in the 1 kHz movie timescale is 88 200 samples at 44.1 kHz.
        assert_eq!(
            info.edit,
            Some(Edit {
                media_time: 2112,
                duration: 88_200
            })
        );
    }

    #[test]
    fn skips_empty_edits_and_ignores_edited_timelines() {
        let empty_then_real = file(None, &[(500, -1), (1_000, 1024)]);
        let info = probe(&mut std::io::Cursor::new(empty_then_real)).unwrap();
        assert_eq!(
            info.edit,
            Some(Edit {
                media_time: 1024,
                duration: 44_100
            })
        );
        let two_edits = file(None, &[(500, 0), (500, 44_100)]);
        assert_eq!(probe(&mut std::io::Cursor::new(two_edits)), None);
    }
}
