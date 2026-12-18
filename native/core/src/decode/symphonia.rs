//! Symphonia-backed decoding with gapless trimming and sample-accurate seeks.
//!
//! Every decoded packet is cut to the frames that belong to the presented stream:
//! - Packet trims (`trim_start` / `trim_end`) set by the demuxer. MP3 and Vorbis decoders apply
//!   these themselves; for every other codec they are applied here (MKV codec delay, Ogg Opus end
//!   padding, CAF priming).
//! - The stream's start (`origin`): Ogg Opus pre-skip, or an MP4's encoder delay from `iTunSMPB`
//!   (AAC) or its edit list. Timestamps before it are encoder priming, never presented.
//! - The stream's end, from the same MP4 information.
//! - After a seek, everything before the requested timestamp, across as many packets as the
//!   demuxer rewound (it may land several packets early).

use std::sync::OnceLock;

use symphonia::core::codecs::audio::well_known::{
    CODEC_ID_AAC, CODEC_ID_MP1, CODEC_ID_MP2, CODEC_ID_MP3, CODEC_ID_OPUS, CODEC_ID_VORBIS,
};
use symphonia::core::codecs::audio::{AudioCodecId, AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::common::Tier;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo, Track, TrackType};
use symphonia::core::packet::Packet;
use symphonia::core::units::{Time, TimeBase, Timestamp};
use symphonia_opus::OpusDecoder;

use super::gapless::Mp4Gapless;
use super::remix_in_place;
use crate::error::{CoreError, Result};

fn codec_registry() -> &'static CodecRegistry {
    static REGISTRY: OnceLock<CodecRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut codecs = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut codecs);
        codecs.register_audio_decoder_at_tier::<OpusDecoder>(Tier::Fallback);
        codecs
    })
}

/// Stream properties `AudioFile` publishes.
pub(super) struct StreamInfo {
    pub sample_rate: u32,
    pub channels: usize,
    pub bits_per_sample: Option<u8>,
    pub duration: Option<f64>,
    pub num_frames: Option<u64>,
}

/// Converts between track timestamps and frames at the decoded sample rate.
#[derive(Clone, Copy)]
struct Clock {
    time_base: Option<TimeBase>,
    sample_rate: u32,
}

impl Clock {
    /// Timestamp units per decoded frame (1 when the time base is 1 / sample rate).
    fn ts_per_frame(self) -> f64 {
        match self.time_base {
            Some(tb) => tb.denom.get() as f64 / (tb.numer.get() as f64 * self.sample_rate as f64),
            None => 1.0,
        }
    }

    fn ts_to_frames(self, ts: i64) -> i64 {
        (ts as f64 / self.ts_per_frame()).round() as i64
    }

    fn frames_to_ts(self, frames: u64) -> i64 {
        (frames as f64 * self.ts_per_frame()).round() as i64
    }

    fn ts_to_seconds(self, ts: i64) -> f64 {
        ts as f64 / self.ts_per_frame() / self.sample_rate as f64
    }

    fn seconds_to_ts(self, seconds: f64) -> i64 {
        (seconds * self.sample_rate as f64 * self.ts_per_frame()).round() as i64
    }
}

pub(super) struct SymphoniaStream {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    window: Window,
    scratch: Vec<f32>,
}

/// Which timestamps of the track are presented.
struct Window {
    clock: Clock,
    /// The decoder applies packet trims itself (MP3, Vorbis).
    self_trimming: bool,
    /// Timestamp of the first presented frame.
    origin: i64,
    /// Timestamp one past the last presented frame, when the container states it.
    end: Option<i64>,
    /// After a seek: the first timestamp to present.
    skip_until: Option<i64>,
}

impl SymphoniaStream {
    pub fn open(
        format: Box<dyn FormatReader>,
        mp4: Option<Mp4Gapless>,
    ) -> Result<(Self, StreamInfo)> {
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| CoreError::Unsupported("No audio track".into()))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|params| params.audio())
            .ok_or_else(|| CoreError::Unsupported("Unknown audio codec".into()))?
            .clone();
        let decoder = codec_registry()
            .make_audio_decoder(&params, &AudioDecoderOptions::default())
            .map_err(|error| CoreError::Unsupported(error.to_string()))?;
        let sample_rate = params
            .sample_rate
            .filter(|rate| *rate > 0)
            .or_else(|| (params.codec == CODEC_ID_OPUS).then_some(48_000))
            .ok_or_else(|| CoreError::Unsupported("Unknown sample rate".into()))?;
        let clock = Clock {
            time_base: track.time_base,
            sample_rate,
        };
        let codec = params.codec;
        let self_trimming = matches!(
            codec,
            CODEC_ID_MP1 | CODEC_ID_MP2 | CODEC_ID_MP3 | CODEC_ID_VORBIS
        );
        let (origin, end) = if self_trimming {
            (0, None)
        } else {
            presented_window(track, codec, clock, mp4)
        };
        let (duration, num_frames) = presented_length(track, codec, clock, origin, end);
        let info = StreamInfo {
            sample_rate,
            channels: params
                .channels
                .as_ref()
                .map(|channels| channels.count())
                .unwrap_or(0),
            bits_per_sample: params
                .bits_per_sample
                .or(params.bits_per_coded_sample)
                .and_then(|bits| u8::try_from(bits).ok())
                .filter(|&bits| bits > 0),
            duration,
            num_frames,
        };
        let track_id = track.id;
        let stream = Self {
            format,
            decoder,
            track_id,
            window: Window {
                clock,
                self_trimming,
                origin,
                end,
                skip_until: None,
            },
            scratch: Vec::new(),
        };
        Ok((stream, info))
    }

    /// Decodes the next presented frames into `out` (interleaved, `channels` wide; a stream that
    /// starts at 0 channels adopts the decoder's count). `None` at the end of the stream.
    pub fn next_chunk(
        &mut self,
        out: &mut Vec<f32>,
        channels: &mut usize,
    ) -> Result<Option<usize>> {
        let mut consecutive_errors = 0;
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(None),
                Err(SymphoniaError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(SymphoniaError::IoError(error))
                    if error.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    return Ok(None)
                }
                Err(error) => return Err(CoreError::Decode(error.to_string())),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            if self.window.end.is_some_and(|end| packet.pts.get() >= end) {
                return Ok(None);
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(decoded) => decoded,
                Err(SymphoniaError::DecodeError(message)) => {
                    consecutive_errors += 1;
                    if consecutive_errors > 64 {
                        return Err(CoreError::Decode(message.to_string()));
                    }
                    continue;
                }
                Err(SymphoniaError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(error) => return Err(CoreError::Decode(error.to_string())),
            };
            let frames = decoded.frames();
            let (first, last) = self.window.presented_range(&packet, frames);
            if last <= first {
                continue;
            }
            let decoded_channels = decoded.spec().channels().count();
            if *channels == 0 {
                *channels = decoded_channels;
            }
            self.scratch.resize(frames * decoded_channels, 0.0);
            decoded.copy_to_slice_interleaved(&mut self.scratch[..]);
            out.clear();
            out.extend_from_slice(&self.scratch[first * decoded_channels..last * decoded_channels]);
            if decoded_channels != *channels {
                remix_in_place(out, decoded_channels, *channels);
            }
            self.window.skip_until = None;
            return Ok(Some(last - first));
        }
    }

    /// Seeks to `seconds` after the stream's start; returns where the next chunk starts.
    pub fn seek(&mut self, seconds: f64) -> Result<f64> {
        let window = &mut self.window;
        let target = window.origin + window.clock.seconds_to_ts(seconds);
        let to = match window.clock.time_base {
            Some(_) => SeekTo::Timestamp {
                ts: Timestamp::new(target),
                track_id: self.track_id,
            },
            None => SeekTo::Time {
                time: Time::try_from_secs_f64(seconds).unwrap_or(Time::ZERO),
                track_id: Some(self.track_id),
            },
        };
        let seeked = self
            .format
            .seek(SeekMode::Accurate, to)
            .map_err(|error| CoreError::Decode(error.to_string()))?;
        self.decoder.reset();
        let required = seeked.required_ts.get().max(window.origin);
        window.skip_until = Some(required);
        Ok(window.clock.ts_to_seconds(required - window.origin))
    }
}

impl Window {
    /// The decoded frames `[first, last)` of `packet` that are presented.
    fn presented_range(&self, packet: &Packet, frames: usize) -> (usize, usize) {
        let pts = packet.pts.get();
        let trim_start = packet.trim_start.get() as i64;
        let trim_end = packet.trim_end.get() as i64;
        let clock = self.clock;
        // Timestamp of decoded frame 0, and the frames the packet trims ask to drop.
        let (buffer_ts, mut first, mut last) = if self.self_trimming {
            (pts + trim_start, 0, frames as i64)
        } else {
            let last = frames as i64 - clock.ts_to_frames(trim_end);
            (pts, clock.ts_to_frames(trim_start), last)
        };
        let lower = self.origin.max(self.skip_until.unwrap_or(i64::MIN));
        first = first.max(clock.ts_to_frames(lower.saturating_sub(buffer_ts)));
        if let Some(end) = self.end {
            last = last.min(clock.ts_to_frames(end - buffer_ts));
        }
        let first = first.clamp(0, frames as i64) as usize;
        let last = last.clamp(0, frames as i64) as usize;
        (first, last)
    }
}

/// `(origin, end)` timestamps of the presented stream for codecs the decoder doesn't trim.
fn presented_window(
    track: &Track,
    codec: AudioCodecId,
    clock: Clock,
    mp4: Option<Mp4Gapless>,
) -> (i64, Option<i64>) {
    let total_end = track
        .duration
        .map(|duration| track.start_ts.get() + duration.get() as i64);
    if let Some(mp4) = mp4 {
        if let Some(smpb) = mp4.smpb.filter(|_| codec == CODEC_ID_AAC) {
            let origin = clock.frames_to_ts(smpb.delay);
            let end = if smpb.valid > 0 {
                Some(origin + clock.frames_to_ts(smpb.valid))
            } else {
                total_end.map(|end| end - clock.frames_to_ts(smpb.padding))
            };
            return (origin, end);
        }
        if let Some(edit) = mp4.edit {
            let origin = edit.media_time as i64;
            // Even an edit ending exactly at the media duration must trim the
            // final AAC packet, which can decode to a full 1024-frame block.
            let end = origin.saturating_add(edit.duration.min(i64::MAX as u64) as i64);
            return (origin, Some(total_end.map_or(end, |total| total.min(end))));
        }
    }
    if codec == CODEC_ID_OPUS {
        // Ogg Opus timestamps count the pre-skip (the track's delay); Matroska shifts them
        // negative instead and reports no delay. Ogg marks the end padding with packet trims.
        let origin = track.start_ts.get() + track.delay.map_or(0, i64::from);
        return (origin.max(0), None);
    }
    // Other demuxers (CAF) start the timestamps negative to mark the priming, and report the
    // padding with the valid frame count; the presented stream ends after those frames.
    let end = track
        .padding
        .filter(|&padding| padding > 0)
        .and(track.num_frames)
        .map(|frames| clock.frames_to_ts(frames));
    (0, end)
}

/// `(duration seconds, frames)` of the presented stream.
fn presented_length(
    track: &Track,
    codec: AudioCodecId,
    clock: Clock,
    origin: i64,
    end: Option<i64>,
) -> (Option<f64>, Option<u64>) {
    let valid_ts = end.or_else(|| {
        // Ogg states the last granule position (which counts the pre-skip) as the duration.
        (codec == CODEC_ID_OPUS)
            .then(|| {
                track
                    .duration
                    .map(|duration| track.start_ts.get() + duration.get() as i64)
            })
            .flatten()
    });
    if let Some(end) = valid_ts {
        let valid = (end - origin).max(0);
        let seconds = clock.ts_to_seconds(valid);
        let duration = (seconds.is_finite() && seconds > 0.0).then_some(seconds);
        return (duration, Some(clock.ts_to_frames(valid) as u64));
    }
    let num_frames = track.num_frames;
    let duration = track
        .duration
        .zip(track.time_base)
        .and_then(|(duration, time_base)| time_base.calc_duration(duration))
        .map(|time| time.as_secs_f64())
        .or_else(|| num_frames.map(|frames| frames as f64 / clock.sample_rate as f64))
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0);
    (duration, num_frames)
}

#[test]
fn aac_edit_at_media_end_trims_the_last_packet_and_excludes_priming() {
    use super::gapless::Edit;
    use symphonia::core::units::Duration;

    let mut track = Track::new(1);
    track.duration = Some(Duration::new(31_930));
    let clock = Clock {
        sample_rate: 44_100,
        time_base: None,
    };
    let mp4 = Mp4Gapless {
        smpb: None,
        edit: Some(Edit {
            media_time: 1024,
            duration: 30_906,
        }),
    };
    let (origin, end) = presented_window(&track, CODEC_ID_AAC, clock, Some(mp4));
    assert_eq!((origin, end), (1024, Some(31_930)));
    let (_, frames) = presented_length(&track, CODEC_ID_AAC, clock, origin, end);
    assert_eq!(frames, Some(30_906));
}
