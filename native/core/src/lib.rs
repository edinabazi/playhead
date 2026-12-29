//! Playhead's native core: decoding, analysis, playback, library storage and scanning.

pub mod analysis;
pub mod artwork;
pub mod broker;
pub mod cache;
pub mod cast;
pub mod coreaudio_hal;
pub mod cover_color;
pub mod cue;
pub mod decode;
pub mod desktop_colors;
pub mod discord;
pub mod djay;
pub mod dsd;
pub mod dsp;
pub mod error;
pub(crate) mod fft;
pub mod http_client;
pub mod lastfm;
pub mod library;
pub mod listenbrainz;
pub mod lossless_check;
pub mod playback;
pub mod playback_copy;
pub mod resample;
pub mod scan;
pub mod soundcloud;
pub mod spectrogram;
pub mod stream;
pub mod tags;
pub mod telemetry;
pub mod updater;
pub mod watch;

pub use error::{CoreError, Result};
