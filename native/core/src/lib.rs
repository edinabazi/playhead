//! Playhead's native core: decoding, analysis, playback, library storage and scanning.

pub mod analysis;
pub mod artwork;
pub mod cache;
pub mod decode;
pub mod dsp;
pub mod error;
pub mod library;
pub mod playback;
pub mod resample;
pub mod scan;
pub mod tags;
pub mod watch;

pub use error::{CoreError, Result};
