//! The processing chain the audio callback runs on every block: volume → preamp → parametric
//! (or legacy 10-band) EQ → crossfeed → boost → limiter.
//!
//! EQ edits glide over ~20 ms instead of jumping, so dragging a band never clicks. The limiter
//! only engages when the chain can go over full scale (a boosting EQ curve, volume boost or a
//! positive normalization gain), and otherwise only delays the signal, so flat processing stays
//! bit-exact.

use crate::dsp::{
    db_to_gain, BiquadCoefficients, BiquadState, CrossfeedProcessor, FilterType, Limiter,
    ParametricBand, Smoothed,
};

use super::{
    DspSettings, CHANNELS, EQ_FREQUENCIES, EQ_Q, GAIN_SMOOTHING_SECONDS, MAX_PARAMETRIC_BANDS,
};

/// How long a parametric band takes to glide to its new setting.
const BAND_GLIDE_SECONDS: f64 = 0.02;
/// Frequencies the EQ curve's peak is checked at, to decide whether the limiter is needed.
const PEAK_PROBES: usize = 64;

const FLAT_BAND: ParametricBand = ParametricBand {
    enabled: false,
    filter_type: FilterType::Peaking,
    frequency: 1000.0,
    gain_db: 0.0,
    q: 1.0,
};

pub(super) struct DspChain {
    sample_rate: f64,
    settings: DspSettings,
    volume: Smoothed,
    preamp: Smoothed,
    boost: Smoothed,
    band_gains: [Smoothed; 10],
    applied_band_db: [f64; 10],
    /// Parametric bands as they sound right now, gliding toward `settings.parametric_bands`.
    applied: [ParametricBand; MAX_PARAMETRIC_BANDS],
    applied_len: usize,
    coefficients: [BiquadCoefficients; MAX_PARAMETRIC_BANDS],
    active_bands: [usize; MAX_PARAMETRIC_BANDS],
    active_band_count: usize,
    states: [[BiquadState; MAX_PARAMETRIC_BANDS]; CHANNELS],
    /// The loudest point of the EQ curve (bands only, dB), refreshed when coefficients change.
    curve_peak_db: f64,
    crossfeed: CrossfeedProcessor,
    limiter: Limiter,
    /// True when the last block left every sample exactly as it came in (bar the delay).
    exact: bool,
}

impl DspChain {
    pub(super) fn new(sample_rate: f64, settings: DspSettings) -> Self {
        let smoothed = |value: f64| Smoothed::new(value, GAIN_SMOOTHING_SECONDS, sample_rate);
        let mut chain = Self {
            sample_rate,
            volume: smoothed(Self::volume_target(&settings)),
            preamp: smoothed(db_to_gain(settings.preamp_db)),
            boost: smoothed(Self::boost_target(&settings)),
            band_gains: std::array::from_fn(|index| smoothed(settings.gains_db[index])),
            applied_band_db: [f64::NAN; 10],
            applied: [FLAT_BAND; MAX_PARAMETRIC_BANDS],
            applied_len: 0,
            coefficients: [BiquadCoefficients::IDENTITY; MAX_PARAMETRIC_BANDS],
            active_bands: [0; MAX_PARAMETRIC_BANDS],
            active_band_count: 0,
            states: [[BiquadState::default(); MAX_PARAMETRIC_BANDS]; CHANNELS],
            curve_peak_db: 0.0,
            crossfeed: CrossfeedProcessor::new(sample_rate),
            limiter: Limiter::new(CHANNELS, sample_rate),
            exact: true,
            settings,
        };
        chain.snap_parametric();
        chain.update_coefficients(0);
        chain
    }

    fn volume_target(settings: &DspSettings) -> f64 {
        if settings.muted {
            0.0
        } else {
            settings.volume.clamp(0.0, 1.0)
        }
    }

    fn boost_target(settings: &DspSettings) -> f64 {
        if settings.boost_gain.is_finite() {
            settings.boost_gain.max(0.0)
        } else {
            1.0
        }
    }

    /// Whether the last processed block passed through untouched.
    pub(super) fn muted(&self) -> bool {
        self.settings.muted
    }

    pub(super) fn was_exact(&self) -> bool {
        self.exact
    }

    /// Takes new settings and returns the old ones, so the caller can drop them off the audio
    /// thread.
    pub(super) fn apply(&mut self, settings: DspSettings) -> DspSettings {
        let reentered = settings.processing_enabled && !self.settings.processing_enabled;
        if reentered {
            self.reset_filters();
            self.limiter.reset();
        } else if settings.crossfeed_enabled && !self.settings.crossfeed_enabled {
            self.crossfeed.reset();
        }
        self.volume.target = Self::volume_target(&settings);
        self.preamp.target = db_to_gain(settings.preamp_db);
        self.boost.target = Self::boost_target(&settings);
        for (band, gain) in self.band_gains.iter_mut().zip(settings.gains_db.iter()) {
            band.target = if gain.is_finite() { *gain } else { 0.0 };
        }
        let old = std::mem::replace(&mut self.settings, settings);
        if reentered {
            self.snap_parametric();
        } else {
            self.follow_topology(&old.parametric_bands);
        }
        old
    }

    fn reset_filters(&mut self) {
        for channel in self.states.iter_mut() {
            channel.iter_mut().for_each(BiquadState::reset);
        }
        self.crossfeed.reset();
    }

    /// Jumps every band straight to its target, as when processing starts.
    fn snap_parametric(&mut self) {
        let targets = &self.settings.parametric_bands;
        self.applied_len = targets.len().min(MAX_PARAMETRIC_BANDS);
        for (slot, band) in self.applied.iter_mut().zip(targets.iter()) {
            *slot = *band;
        }
        self.rebuild_parametric_coefficients();
    }

    /// Keeps each band's filter state across an edit: bands that only moved keep theirs, a band
    /// added or removed shifts the others, and a changed filter type starts that band afresh.
    fn follow_topology(&mut self, old: &[ParametricBand]) {
        let new_len = self
            .settings
            .parametric_bands
            .len()
            .min(MAX_PARAMETRIC_BANDS);
        let old_len = self.applied_len;
        let new = |s: &Self, i: usize| s.settings.parametric_bands.get(i).copied();
        if new_len == old_len {
            for index in 0..new_len {
                if new(self, index).map(|b| b.filter_type) != Some(self.applied[index].filter_type)
                {
                    self.restart_band(index);
                }
            }
        } else if new_len == old_len + 1 {
            // Where the new band went in: the first place the lists stop matching.
            let at = (0..old_len)
                .find(|&i| old.get(i).copied() != new(self, i))
                .unwrap_or(old_len);
            for index in (at..old_len).rev() {
                self.move_band(index, index + 1);
            }
            self.applied_len = new_len;
            self.restart_band(at);
        } else if new_len + 1 == old_len {
            let at = (0..new_len)
                .find(|&i| old.get(i).copied() != new(self, i))
                .unwrap_or(new_len);
            for index in at..new_len {
                self.move_band(index + 1, index);
            }
            self.applied_len = new_len;
        } else {
            self.reset_filters();
            self.snap_parametric();
            return;
        }
        self.applied_len = new_len;
    }

    fn move_band(&mut self, from: usize, to: usize) {
        self.applied[to] = self.applied[from];
        self.coefficients[to] = self.coefficients[from];
        for channel in self.states.iter_mut() {
            channel[to] = channel[from];
        }
    }

    /// Starts a band from silence: gain bands fade in from 0 dB, pass filters switch at once.
    fn restart_band(&mut self, index: usize) {
        let Some(target) = self.settings.parametric_bands.get(index).copied() else {
            return;
        };
        self.applied[index] = if target.filter_type.uses_gain() {
            ParametricBand {
                gain_db: 0.0,
                ..target
            }
        } else {
            target
        };
        self.coefficients[index] =
            BiquadCoefficients::from_parametric(&self.applied[index], self.sample_rate);
        for channel in self.states.iter_mut() {
            channel[index].reset();
        }
    }

    /// Moves every band a step toward its target; true if any band changed.
    fn glide_parametric(&mut self, frames: usize) -> bool {
        let step = 1.0 - (-(frames as f64) / (BAND_GLIDE_SECONDS * self.sample_rate)).exp();
        let mut changed = false;
        for index in 0..self.applied_len {
            let Some(target) = self.settings.parametric_bands.get(index).copied() else {
                continue;
            };
            let applied = &mut self.applied[index];
            let before = *applied;
            if target.filter_type.uses_gain() {
                // A band switched off fades to 0 dB before it stops processing.
                let target_gain = if target.enabled { target.gain_db } else { 0.0 };
                applied.gain_db = glide(applied.gain_db, target_gain, step, 1e-3);
                applied.enabled = target.enabled || applied.gain_db.abs() > 1e-4;
            } else {
                applied.enabled = target.enabled;
            }
            applied.filter_type = target.filter_type;
            applied.frequency = glide_log(applied.frequency, target.frequency, step);
            applied.q = glide_log(applied.q, target.q, step);
            if *applied != before {
                self.coefficients[index] =
                    BiquadCoefficients::from_parametric(applied, self.sample_rate);
                changed = true;
            }
        }
        changed
    }

    fn rebuild_parametric_coefficients(&mut self) {
        for index in 0..self.applied_len {
            self.coefficients[index] =
                BiquadCoefficients::from_parametric(&self.applied[index], self.sample_rate);
        }
        self.collect_active_parametric();
    }

    fn collect_active_parametric(&mut self) {
        let mut active = 0usize;
        for index in 0..self.applied_len {
            if self.applied[index].is_active() {
                self.active_bands[active] = index;
                active += 1;
            }
        }
        self.active_band_count = active;
        self.curve_peak_db = self.curve_peak();
    }

    /// The highest point of the active bands' combined response, in dB.
    fn curve_peak(&self) -> f64 {
        let active = &self.active_bands[..self.active_band_count];
        if active.is_empty() {
            return 0.0;
        }
        let nyquist = self.sample_rate * 0.5;
        let probe = |frequency: f64| -> f64 {
            active
                .iter()
                .map(|&band| self.coefficients[band].magnitude_db(frequency, self.sample_rate))
                .sum()
        };
        let mut peak = f64::MIN;
        for index in 0..PEAK_PROBES {
            let frequency = 20.0 * (nyquist / 20.0).powf(index as f64 / (PEAK_PROBES - 1) as f64);
            peak = peak.max(probe(frequency.min(nyquist * 0.999)));
        }
        for &band in active {
            peak = peak.max(probe(self.applied[band].frequency.min(nyquist * 0.999)));
        }
        peak
    }

    fn update_coefficients(&mut self, frames: usize) {
        if !self.settings.parametric_bands.is_empty() || self.applied_len > 0 {
            if self.glide_parametric(frames) {
                self.collect_active_parametric();
            }
            return;
        }
        let mut active = 0usize;
        for index in 0..EQ_FREQUENCIES.len() {
            let gain_db = self.band_gains[index].advance(frames);
            if gain_db != self.applied_band_db[index] {
                self.applied_band_db[index] = gain_db;
                self.coefficients[index] = if gain_db.abs() < 1e-6 {
                    BiquadCoefficients::IDENTITY
                } else {
                    BiquadCoefficients::peaking(
                        EQ_FREQUENCIES[index],
                        EQ_Q,
                        gain_db,
                        self.sample_rate,
                    )
                };
            }
            if self.applied_band_db[index].abs() >= 1e-6 {
                self.active_bands[active] = index;
                active += 1;
            }
        }
        self.active_band_count = active;
        self.curve_peak_db = self
            .applied_band_db
            .iter()
            .map(|g| g.max(0.0))
            .fold(0.0, f64::max);
    }

    /// True when some sample could leave the chain louder than full scale.
    fn needs_limiter(&self) -> bool {
        let boosting = self.boost.target > 1.0 + 1e-6 || self.boost.current > 1.0 + 1e-6;
        let preamp_db = self
            .settings
            .preamp_db
            .max(crate::dsp::gain_to_db(self.preamp.current));
        boosting || self.curve_peak_db + preamp_db > 1e-3
    }

    /// Processes interleaved stereo in place. Returns the deepest limiter reduction (dB, ≤ 0).
    pub(super) fn process(&mut self, samples: &mut [f32]) -> f64 {
        let frames = samples.len() / CHANNELS;
        let mut deepest = 0.0f64;
        if !self.settings.processing_enabled {
            // Bit-exact passthrough when DSP is off and volume is settled at 1.0 (100%).
            if self.volume.is_settled() && self.volume.current == 1.0 {
                self.exact = true;
                return 0.0;
            }
            for frame in samples.as_chunks_mut::<CHANNELS>().0 {
                let volume = self.volume.next() as f32;
                frame[0] *= volume;
                frame[1] *= volume;
            }
            self.exact = false;
            return 0.0;
        }
        self.update_coefficients(frames);
        self.limiter.engaged = self.needs_limiter();
        let active = &self.active_bands[..self.active_band_count];
        let crossfeed_on = self.settings.crossfeed_enabled;
        let mut exact = active.is_empty() && !crossfeed_on;
        for frame in samples.as_chunks_mut::<CHANNELS>().0 {
            let input_gain = self.volume.next() * self.preamp.next();
            let boost = self.boost.next();
            exact &= input_gain == 1.0 && boost == 1.0;
            let mut values = [frame[0] as f64 * input_gain, frame[1] as f64 * input_gain];
            for (channel, value) in values.iter_mut().enumerate() {
                let states = &mut self.states[channel];
                for &band in active {
                    *value = states[band].process(&self.coefficients[band], *value);
                }
            }
            if crossfeed_on {
                let (left, right) = self.crossfeed.process_stereo(values[0], values[1]);
                values = [left, right];
            }
            frame[0] = (values[0] * boost) as f32;
            frame[1] = (values[1] * boost) as f32;
            self.limiter.process_frame(frame);
            deepest = deepest.min(self.limiter.reduction_db);
            // Anything still over full scale would clip in the converter anyway.
            frame[0] = frame[0].clamp(-1.0, 1.0);
            frame[1] = frame[1].clamp(-1.0, 1.0);
        }
        self.exact = exact && deepest == 0.0;
        deepest
    }
}

fn glide(current: f64, target: f64, step: f64, snap: f64) -> f64 {
    let next = current + (target - current) * step;
    if (target - next).abs() < snap {
        target
    } else {
        next
    }
}

fn glide_log(current: f64, target: f64, step: f64) -> f64 {
    if current <= 0.0 || target <= 0.0 {
        return target;
    }
    let next = (current.ln() + (target.ln() - current.ln()) * step).exp();
    if (next / target).ln().abs() < 1e-4 {
        target
    } else {
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_block(frames: usize, amplitude: f32) -> Vec<f32> {
        (0..frames)
            .flat_map(|index| {
                let value = amplitude * (index as f32 * 0.05).sin();
                [value, value]
            })
            .collect()
    }

    #[test]
    fn bypassed_chain_only_applies_volume() {
        let settings = DspSettings {
            volume: 0.5,
            ..DspSettings::default()
        };
        let mut chain = DspChain::new(48_000.0, settings);
        let mut block = vec![1.0f32; 2 * 64];
        chain.process(&mut block);
        assert!(block.iter().all(|sample| (*sample - 0.5).abs() < 1e-6));
    }

    #[test]
    fn bypassed_unity_volume_is_bit_exact_passthrough() {
        let mut chain = DspChain::new(48_000.0, DspSettings::default());
        let original = vec![0.123_456_7f32, -0.765_432_1, 0.000_001, -0.999_999];
        let mut block = original.clone();
        chain.process(&mut block);
        assert_eq!(block, original);
        assert!(chain.was_exact());
    }

    #[test]
    fn flat_processing_is_bit_exact_even_at_full_scale() {
        // The EQ switched on with nothing to do must not touch a master that peaks at 0 dBFS.
        let settings = DspSettings {
            processing_enabled: true,
            parametric_bands: crate::dsp::ParametricBand::peaking(1000.0, 0.0, 1.0)
                .pipe(|band| vec![band; 5]),
            ..DspSettings::default()
        };
        let mut chain = DspChain::new(48_000.0, settings);
        let input = sine_block(4_800, 1.0);
        let mut block = input.clone();
        chain.process(&mut block);
        let delay = chain.limiter.latency_frames() * CHANNELS;
        assert_eq!(&block[delay..], &input[..input.len() - delay]);
        assert!(chain.was_exact());
    }

    #[test]
    fn a_boosting_curve_engages_the_limiter_and_stays_under_full_scale() {
        let settings = DspSettings {
            processing_enabled: true,
            boost_gain: 2.0,
            gains_db: [12.0; 10],
            ..DspSettings::default()
        };
        let mut chain = DspChain::new(48_000.0, settings);
        let mut block = sine_block(48_000, 1.0);
        let deepest = chain.process(&mut block);
        let ceiling = db_to_gain(crate::dsp::LIMITER_CEILING_DB) as f32;
        assert!(block.iter().all(|sample| sample.abs() <= ceiling + 1e-6));
        assert!(deepest < -0.5);
    }

    #[test]
    fn a_cut_only_curve_leaves_the_limiter_off() {
        let settings = DspSettings {
            processing_enabled: true,
            parametric_bands: vec![crate::dsp::ParametricBand::peaking(1000.0, -6.0, 1.0)],
            ..DspSettings::default()
        };
        let mut chain = DspChain::new(48_000.0, settings);
        let mut block = sine_block(4_800, 1.0);
        chain.process(&mut block);
        assert!(!chain.limiter.engaged);
    }

    #[test]
    fn band_edits_glide_instead_of_jumping() {
        let band = crate::dsp::ParametricBand::peaking(1000.0, 0.0, 1.0);
        let settings = DspSettings {
            processing_enabled: true,
            parametric_bands: vec![band],
            ..DspSettings::default()
        };
        let mut chain = DspChain::new(48_000.0, settings.clone());
        let mut moved = settings;
        moved.parametric_bands[0].gain_db = 9.0;
        chain.apply(moved);
        let mut block = sine_block(64, 0.1);
        chain.process(&mut block);
        let first = chain.applied[0].gain_db;
        assert!(first > 0.0 && first < 3.0, "after one small block: {first}");
        for _ in 0..100 {
            let mut block = sine_block(256, 0.1);
            chain.process(&mut block);
        }
        assert_eq!(chain.applied[0].gain_db, 9.0);
    }

    #[test]
    fn adding_a_band_keeps_the_others_running() {
        let bands = vec![
            crate::dsp::ParametricBand::peaking(100.0, 3.0, 1.0),
            crate::dsp::ParametricBand::peaking(1000.0, -3.0, 1.0),
        ];
        let settings = DspSettings {
            processing_enabled: true,
            parametric_bands: bands,
            ..DspSettings::default()
        };
        let mut chain = DspChain::new(48_000.0, settings.clone());
        let mut block = sine_block(512, 0.3);
        chain.process(&mut block);
        let state_before = chain.states[0][1];
        let mut more = settings;
        more.parametric_bands
            .push(crate::dsp::ParametricBand::peaking(5000.0, 2.0, 1.0));
        chain.apply(more);
        assert_eq!(
            format!("{:?}", chain.states[0][1]),
            format!("{state_before:?}")
        );
        assert_eq!(chain.applied[2].gain_db, 0.0, "the new band fades in");
    }

    trait Pipe: Sized {
        fn pipe<T>(self, f: impl FnOnce(Self) -> T) -> T {
            f(self)
        }
    }
    impl<T> Pipe for T {}
}
