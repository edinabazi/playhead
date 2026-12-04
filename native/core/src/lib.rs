//! Playhead's native core: decoding, analysis, playback, library storage and scanning.

pub mod analysis;
pub mod artwork;
pub mod cache;
pub mod cast;
pub mod decode;
pub mod dsp;
pub mod error;
pub mod http_client;
pub mod library;
pub mod playback;
pub mod playback_copy;
pub mod resample;
pub mod scan;
pub mod stream;
pub mod tags;
pub mod watch;

pub use error::{CoreError, Result};
