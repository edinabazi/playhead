//! Streaming audio decoding on top of Symphonia. Every consumer (analysis, playback) reads a file
//! through `AudioFile`, which yields interleaved `f32` frames and supports sample-accurate seeks.

use std::fs::File;
use std::path::Path;

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase, Timestamp};

use crate::error::{CoreError, Result};

pub struct AudioFile {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    pub sample_rate: u32,
    pub channels: usize,
    /// Duration in seconds when the container states it.
    pub duration: Option<f64>,
    /// Number of playable frames when the container states it.
    pub num_frames: Option<u64>,
    /// Frames before this timestamp are dropped after an accurate seek.
    skip_until: Option<Timestamp>,
    /// Source position, in frames, of the next frame `next_chunk` returns.
    position_frames: u64,
}

impl AudioFile {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        let mss = MediaSourceStream::new(
            Box::new(file),
            MediaSourceStreamOptions { buffer_len: 256 * 1024 },
        );
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|value| value.to_str()) {
            hint.with_extension(&extension.to_ascii_lowercase());
        }
        let format = symphonia::default::get_probe()
            .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
            .map_err(|error| CoreError::Unsupported(error.to_string()))?;
        Self::from_format(format)
    }

    fn from_format(format: Box<dyn FormatReader>) -> Result<Self> {
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| CoreError::Unsupported("No audio track".into()))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|params| params.audio())
            .ok_or_else(|| CoreError::Unsupported("Unknown audio codec".into()))?
            .clone();
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(&params, &AudioDecoderOptions::default())
            .map_err(|error| CoreError::Unsupported(error.to_string()))?;
        let sample_rate = params
            .sample_rate
            .filter(|rate| *rate > 0)
            .ok_or_else(|| CoreError::Unsupported("Unknown sample rate".into()))?;
        let channels = params.channels.as_ref().map(|channels| channels.count()).unwrap_or(0);
        let time_base = track.time_base;
        let num_frames = track.num_frames;
        let duration = track
            .duration
            .zip(time_base)
            .and_then(|(duration, time_base)| time_base.calc_duration(duration))
            .map(|time| time.as_secs_f64())
            .or_else(|| num_frames.map(|frames| frames as f64 / sample_rate as f64))
            .filter(|seconds| seconds.is_finite() && *seconds > 0.0);
        let track_id = track.id;
        Ok(Self {
            format,
            decoder,
            track_id,
            time_base,
            sample_rate,
            channels,
            duration,
            num_frames,
            skip_until: None,
            position_frames: 0,
        })
    }

    /// Seconds of the next frame `next_chunk` will return.
    pub fn position_seconds(&self) -> f64 {
        self.position_frames as f64 / self.sample_rate as f64
    }

    /// Decodes the next packet into `out` as interleaved samples. Returns the number of frames
    /// written, or `None` at the end of the stream. Corrupt packets are skipped, like browsers do.
    pub fn next_chunk(&mut self, out: &mut Vec<f32>) -> Result<Option<usize>> {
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
            if frames == 0 {
                continue;
            }
            let channels = decoded.spec().channels().count();
            if self.channels == 0 {
                self.channels = channels;
            }
            out.clear();
            out.resize(frames * channels, 0.0);
            decoded.copy_to_slice_interleaved(&mut out[..]);
            if channels != self.channels {
                remix_in_place(out, channels, self.channels);
            }

            let mut skip = 0usize;
            if let Some(target) = self.skip_until {
                let packet_ts = packet.pts;
                if packet_ts < target {
                    let difference = target.get() - packet_ts.get();
                    let frames_to_skip = self.timestamp_delta_to_frames(difference);
                    skip = frames_to_skip.min(frames);
                }
                self.skip_until = None;
                if skip > 0 {
                    out.drain(..skip * self.channels);
                }
            }
            let written = frames - skip;
            if written == 0 {
                continue;
            }
            self.position_frames += written as u64;
            return Ok(Some(written));
        }
    }

    fn timestamp_delta_to_frames(&self, delta: i64) -> usize {
        if delta <= 0 {
            return 0;
        }
        match self.time_base {
            Some(time_base) => {
                let seconds = delta as f64 * time_base.numer.get() as f64 / time_base.denom.get() as f64;
                (seconds * self.sample_rate as f64).round() as usize
            }
            None => delta as usize,
        }
    }

    /// Seeks to `seconds` and returns the position the next chunk starts at.
    pub fn seek(&mut self, seconds: f64) -> Result<f64> {
        let seconds = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
        if seconds == 0.0 && self.position_frames == 0 {
            return Ok(0.0);
        }
        let time = Time::try_from_secs_f64(seconds).unwrap_or(Time::ZERO);
        let seeked = self
            .format
            .seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(self.track_id) })
            .map_err(|error| CoreError::Decode(error.to_string()))?;
        self.decoder.reset();
        self.skip_until = Some(seeked.required_ts);
        let actual = self
            .time_base
            .and_then(|time_base| time_base.calc_time(seeked.required_ts))
            .map(|time| time.as_secs_f64())
            .unwrap_or(seconds);
        self.position_frames = (actual * self.sample_rate as f64).round().max(0.0) as u64;
        Ok(actual)
    }
}

/// Maps a decoded packet with an unexpected channel count onto the stream's channel layout.
fn remix_in_place(samples: &mut Vec<f32>, from: usize, to: usize) {
    if from == 0 || to == 0 {
        return;
    }
    let frames = samples.len() / from;
    let mut remixed = vec![0.0f32; frames * to];
    for frame in 0..frames {
        let input = &samples[frame * from..frame * from + from];
        let output = &mut remixed[frame * to..frame * to + to];
        if from == 1 {
            output.fill(input[0]);
        } else if to == 1 {
            output[0] = input.iter().sum::<f32>() / from as f32;
        } else {
            for (channel, value) in output.iter_mut().enumerate() {
                *value = input[channel.min(from - 1)];
            }
        }
    }
    *samples = remixed;
}

/// Decodes `path` from start to end, handing each chunk to `on_chunk`. Used by analysis.
pub fn decode_all(
    path: &Path,
    mut on_chunk: impl FnMut(&[f32], usize) -> bool,
) -> Result<AudioFile> {
    let mut file = AudioFile::open(path)?;
    let mut buffer = Vec::new();
    while let Some(_frames) = file.next_chunk(&mut buffer)? {
        if !on_chunk(&buffer, file.channels) {
            return Err(CoreError::Cancelled);
        }
    }
    Ok(file)
}
