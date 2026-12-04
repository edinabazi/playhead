//! Seekable and live HTTP(S) `MediaSource` for Symphonia, enabling direct streaming playback of
//! HTTP URLs, WebDAV audio files, Subsonic/Navidrome, and Jellyfin streams through `PlaybackEngine`.

use std::collections::VecDeque;
use std::io::{self, Read, Seek, SeekFrom};
use std::time::Duration;

use parking_lot::Mutex;
use symphonia::core::io::MediaSource;

use crate::error::{CoreError, Result};
use crate::http_client::{self, HttpRequest};

/// Size of each HTTP Range fetch block (256 KiB balances round-trips and seek latency).
const BLOCK_SIZE: u64 = 256 * 1024;
/// Keep up to 8 blocks (2 MiB) cached in memory for instant probes, small rewinds, and loops.
const MAX_CACHED_BLOCKS: usize = 8;
const STREAM_TIMEOUT: Duration = Duration::from_secs(20);

enum Mode {
    /// Server supports byte ranges: block-cached random-access streaming.
    Seekable {
        total_len: u64,
        position: u64,
        blocks: VecDeque<(u64, Vec<u8>)>,
    },
    /// Server does not advertise ranges (e.g., live internet radio): sequential reader.
    Live {
        reader: Mutex<Box<dyn Read + Send>>,
        total_len: Option<u64>,
        position: u64,
    },
}

/// Symphonia `MediaSource` backed by HTTP/HTTPS with range-based seeking and block caching.
pub struct HttpMediaSource {
    url: String,
    headers: Vec<(String, String)>,
    mode: Mode,
}

impl HttpMediaSource {
    pub fn open(url: String, headers: Vec<(String, String)>) -> Result<Self> {
        // Probe length and Range support with HEAD first; fall back to Range 0-0 GET if HEAD fails.
        let (total_len, range_ok) = probe_stream(&url, &headers)?;
        if let (Some(total_len), true) = (total_len, range_ok) {
            return Ok(Self {
                url,
                headers,
                mode: Mode::Seekable {
                    total_len,
                    position: 0,
                    blocks: VecDeque::with_capacity(MAX_CACHED_BLOCKS),
                },
            });
        }
        // Live or non-range server: open a sequential GET stream.
        let mut req = HttpRequest::get(&url).timeout(STREAM_TIMEOUT);
        req.headers = headers.clone();
        let resp = http_client::send_stream(&req)?;
        if resp.status >= 400 {
            return Err(CoreError::Other(format!(
                "HTTP {} opening stream",
                resp.status
            )));
        }
        let len = total_len.or_else(|| {
            resp.header("content-length")
                .and_then(|v| v.parse::<u64>().ok())
        });
        Ok(Self {
            url,
            headers,
            mode: Mode::Live {
                reader: Mutex::new(resp.reader),
                total_len: len,
                position: 0,
            },
        })
    }

    fn fetch_block(&self, block_index: u64, total_len: u64) -> io::Result<Vec<u8>> {
        let start = block_index * BLOCK_SIZE;
        if start >= total_len {
            return Ok(Vec::new());
        }
        let end = (start + BLOCK_SIZE - 1).min(total_len - 1);
        let range_value = format!("bytes={start}-{end}");

        let mut last_error = None;
        for _ in 0..2 {
            let mut req = HttpRequest::get(&self.url)
                .timeout(STREAM_TIMEOUT)
                .header("Range", range_value.clone());
            req.headers.extend(self.headers.clone());
            match http_client::send(&req) {
                Ok(resp) if resp.status == 206 => return Ok(resp.body),
                Ok(resp) if resp.status == 200 => {
                    // Server ignored Range and returned full body; slice requested window if present.
                    let s = start as usize;
                    let e = (end as usize + 1).min(resp.body.len());
                    if s < resp.body.len() {
                        return Ok(resp.body[s..e].to_vec());
                    }
                    return Ok(Vec::new());
                }
                Ok(resp) => {
                    last_error = Some(io::Error::other(format!(
                        "HTTP {} reading range {range_value}",
                        resp.status
                    )));
                }
                Err(error) => {
                    last_error = Some(io::Error::other(error.to_string()));
                }
            }
        }
        Err(last_error.unwrap_or_else(|| io::Error::other("Failed to read HTTP audio range")))
    }
}

fn probe_stream(url: &str, headers: &[(String, String)]) -> Result<(Option<u64>, bool)> {
    let mut head_req = HttpRequest::head(url).timeout(STREAM_TIMEOUT);
    head_req.headers = headers.to_vec();
    if let Ok(resp) = http_client::send(&head_req) {
        if resp.status < 400 {
            let len = resp
                .header("content-length")
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|&n| n > 0);
            let accepts_ranges = resp
                .header("accept-ranges")
                .is_some_and(|v| v.to_ascii_lowercase().contains("bytes"));
            if len.is_some() && accepts_ranges {
                return Ok((len, true));
            }
            if len.is_some() {
                // Some servers (e.g., Subsonic/WebDAV) support Range even without Accept-Ranges on HEAD.
                if let Ok(Some(range_len)) = probe_range_zero(url, headers) {
                    return Ok((Some(range_len), true));
                }
                return Ok((len, false));
            }
        }
    }
    if let Ok(Some(range_len)) = probe_range_zero(url, headers) {
        return Ok((Some(range_len), true));
    }
    Ok((None, false))
}

fn probe_range_zero(url: &str, headers: &[(String, String)]) -> Result<Option<u64>> {
    let mut req = HttpRequest::get(url)
        .timeout(STREAM_TIMEOUT)
        .header("Range", "bytes=0-0");
    req.headers.extend(headers.iter().cloned());
    let resp = http_client::send(&req)?;
    if resp.status == 206 {
        if let Some(cr) = resp.header("content-range") {
            if let Some(total) = cr.rsplit('/').next().and_then(|s| s.parse::<u64>().ok()) {
                return Ok(Some(total));
            }
        }
    }
    Ok(None)
}

impl Read for HttpMediaSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        match &mut self.mode {
            Mode::Live {
                reader, position, ..
            } => {
                let n = reader.lock().read(buf)?;
                *position += n as u64;
                Ok(n)
            }
            Mode::Seekable {
                total_len,
                position,
                blocks,
            } => {
                let total = *total_len;
                let pos = *position;
                if pos >= total {
                    return Ok(0);
                }
                let block_idx = pos / BLOCK_SIZE;
                let offset = (pos % BLOCK_SIZE) as usize;
                let existing_pos = blocks.iter().position(|(idx, _)| *idx == block_idx);
                let data: &[u8] = if let Some(i) = existing_pos {
                    // Touch LRU entry.
                    if i + 1 != blocks.len() {
                        if let Some(entry) = blocks.remove(i) {
                            blocks.push_back(entry);
                        }
                    }
                    &blocks.back().expect("block present").1
                } else {
                    let url = self.url.clone();
                    let headers = self.headers.clone();
                    let fetched = fetch_block_standalone(&url, &headers, block_idx, total)?;
                    if blocks.len() >= MAX_CACHED_BLOCKS {
                        blocks.pop_front();
                    }
                    blocks.push_back((block_idx, fetched));
                    &blocks.back().expect("block inserted").1
                };
                if offset >= data.len() {
                    return Ok(0);
                }
                let available = data.len() - offset;
                let to_copy = available.min(buf.len());
                buf[..to_copy].copy_from_slice(&data[offset..offset + to_copy]);
                *position += to_copy as u64;
                Ok(to_copy)
            }
        }
    }
}

fn fetch_block_standalone(
    url: &str,
    headers: &[(String, String)],
    block_index: u64,
    total_len: u64,
) -> io::Result<Vec<u8>> {
    let source = HttpMediaSource {
        url: url.to_string(),
        headers: headers.to_vec(),
        mode: Mode::Seekable {
            total_len,
            position: 0,
            blocks: VecDeque::new(),
        },
    };
    source.fetch_block(block_index, total_len)
}

impl Seek for HttpMediaSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        match &mut self.mode {
            Mode::Live { position, .. } => match pos {
                SeekFrom::Current(0) => Ok(*position),
                _ => Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "Live HTTP stream is not seekable",
                )),
            },
            Mode::Seekable {
                total_len,
                position,
                ..
            } => {
                let next: i128 = match pos {
                    SeekFrom::Start(offset) => i128::from(offset),
                    SeekFrom::End(offset) => i128::from(*total_len) + i128::from(offset),
                    SeekFrom::Current(offset) => i128::from(*position) + i128::from(offset),
                };
                if next < 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Cannot seek before start of HTTP stream",
                    ));
                }
                let clamped = (next as u64).min(*total_len);
                *position = clamped;
                Ok(clamped)
            }
        }
    }
}

impl MediaSource for HttpMediaSource {
    fn is_seekable(&self) -> bool {
        matches!(self.mode, Mode::Seekable { .. })
    }

    fn byte_len(&self) -> Option<u64> {
        match &self.mode {
            Mode::Seekable { total_len, .. } => Some(*total_len),
            Mode::Live { total_len, .. } => *total_len,
        }
    }
}

/// Returns true if `path` is an HTTP or HTTPS URL.
pub fn is_http_url(path: &str) -> bool {
    let lower = path.trim_start();
    lower.starts_with("http://") || lower.starts_with("https://")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::thread;

    use crate::decode::AudioFile;

    fn make_test_wav(seconds: usize) -> Vec<u8> {
        let rate = 16_000u32;
        let frames = rate as usize * seconds;
        let data_len = (frames * 2) as u32;
        let mut wav = Vec::with_capacity(44 + data_len as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        for i in 0..frames {
            let s = ((2.0 * std::f64::consts::PI * 440.0 * i as f64 / rate as f64).sin() * 12_000.0)
                as i16;
            wav.extend_from_slice(&s.to_le_bytes());
        }
        wav
    }

    fn spawn_range_server(payload: Arc<Vec<u8>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            for incoming in listener.incoming().flatten() {
                let data = payload.clone();
                thread::spawn(move || {
                    let mut stream = incoming;
                    let mut req_buf = [0u8; 2048];
                    let Ok(n) = stream.read(&mut req_buf) else {
                        return;
                    };
                    let req = String::from_utf8_lossy(&req_buf[..n]);
                    let is_head = req.starts_with("HEAD ");
                    let range_line = req
                        .lines()
                        .find(|l| l.to_ascii_lowercase().starts_with("range:"));
                    let total = data.len();
                    if is_head {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nAccept-Ranges: bytes\r\nContent-Length: {total}\r\n\r\n"
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        return;
                    }
                    if let Some(line) = range_line {
                        let spec = line.split('=').nth(1).unwrap_or("").trim();
                        let mut parts = spec.split('-');
                        let start: usize = parts.next().unwrap_or("0").parse().unwrap_or(0);
                        let end: usize = parts
                            .next()
                            .filter(|s| !s.is_empty())
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(total - 1)
                            .min(total - 1);
                        let slice = &data[start..=end];
                        let resp = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/wav\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {}\r\n\r\n",
                            slice.len()
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.write_all(slice);
                    } else {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nAccept-Ranges: bytes\r\nContent-Length: {total}\r\n\r\n"
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.write_all(&data);
                    }
                });
            }
        });
        format!("http://{addr}/song.wav")
    }

    #[test]
    fn streams_and_seeks_real_wav_over_http_range() {
        let wav = Arc::new(make_test_wav(2));
        let url = spawn_range_server(wav);
        let mut audio = AudioFile::open_url(&url, Vec::new(), Some("wav")).unwrap();
        assert_eq!(audio.sample_rate, 16_000);
        assert_eq!(audio.channels, 1);

        let seeked = audio.seek(1.0).unwrap();
        assert!((seeked - 1.0).abs() < 0.05);

        let mut buf = Vec::new();
        let mut total_frames = 0usize;
        while let Some(frames) = audio.next_chunk(&mut buf).unwrap() {
            total_frames += frames;
        }
        assert!((15_000..=17_000).contains(&total_frames), "frames={total_frames}");
    }
}
