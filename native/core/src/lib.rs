//! Playhead's native core: decoding, analysis, playback and library storage.

pub mod analysis;
pub mod decode;
pub mod dsp;
pub mod error;
pub mod library;
pub mod playback;
pub mod resample;

pub use error::{CoreError, Result};
