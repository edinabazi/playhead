//! Anti-aliasing / anti-imaging filter settings for each resampler quality.
//!
//! rubato's `sinc_len` counts *input* samples and, when downsampling, it scales the cutoff by the
//! ratio. Left alone, a fixed `sinc_len` therefore gets shorter relative to the output band as the
//! ratio drops: 96k→44.1k with a 128-tap filter drooped 2 dB at 20 kHz and let 22.5 kHz alias in
//! at −21 dB. Here the length is stretched by 1/ratio when downsampling (and the table
//! oversampling shrunk by the same factor, since the slower sinc needs fewer points per input
//! sample), so each quality has the same response relative to the lower of the two rates.
//!
//! Both qualities centre the transition band on the lower Nyquist frequency. At a 44.1 kHz output
//! the band 20–24.1 kHz is the transition: nothing that folds back below 20 kHz survives, and only
//! inaudible 20–22.05 kHz content can receive aliases.
//!
//! Both use a squared Blackman-Harris window (sidelobes far below f32 resolution); length sets the
//! transition width. Measured at 96k/192k → 44.1k (see the tests):
//! - Standard (160 taps): 20 kHz within 0.001 dB; aliases into 0–20 kHz ≤ −140 dB (target: 0.1 dB
//!   and −100 dB; 128 taps would sit right at −101 dB).
//! - High (256 taps): the same at 20 kHz with a ~40% narrower transition band, so the passband
//!   stays flat further up and less of the 20–22.05 kHz band can receive aliases.

use rubato::{SincInterpolationParameters, SincInterpolationType, WindowFunction};

use super::ResamplerQuality;

struct FilterSpec {
    /// Filter length in samples of the lower rate.
    len: usize,
    /// −6 dB point relative to the lower Nyquist frequency.
    cutoff: f32,
    window: WindowFunction,
    /// Table points per sample of the lower rate.
    oversampling: usize,
}

fn spec(quality: ResamplerQuality) -> FilterSpec {
    match quality {
        ResamplerQuality::Standard => FilterSpec {
            len: 160,
            cutoff: 1.0,
            window: WindowFunction::BlackmanHarris2,
            oversampling: 256,
        },
        ResamplerQuality::High => FilterSpec {
            len: 256,
            cutoff: 1.0,
            window: WindowFunction::BlackmanHarris2,
            oversampling: 512,
        },
    }
}

/// rubato parameters for `quality` at `ratio` (output rate / input rate).
pub(super) fn sinc_parameters(
    quality: ResamplerQuality,
    ratio: f64,
) -> SincInterpolationParameters {
    let spec = spec(quality);
    // How many input samples one sample of the lower rate spans.
    let stretch = if ratio < 1.0 { 1.0 / ratio } else { 1.0 };
    let sinc_len = ((spec.len as f64 * stretch).ceil() as usize).next_multiple_of(8);
    let oversampling = ((spec.oversampling as f64 / stretch).ceil() as usize).max(32);
    SincInterpolationParameters {
        sinc_len,
        f_cutoff: Some(spec.cutoff),
        interpolation: SincInterpolationType::Cubic,
        oversampling_factor: oversampling,
        window: spec.window,
    }
}
