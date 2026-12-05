//! The format the DAC is actually fed at (its "physical" format), and raising it to the
//! deepest integer format the device offers so CoreAudio never truncates a 24-bit source.

use super::ffi::{
    addr, get, get_vec, set, AudioDeviceID, AudioObjectID, AudioStreamBasicDescription,
    AudioStreamRangedDescription, AUDIO_FORMAT_FLAG_IS_FLOAT, AUDIO_FORMAT_FLAG_IS_NON_MIXABLE,
    AUDIO_FORMAT_LINEAR_PCM, PROP_AVAILABLE_PHYSICAL_FORMATS, PROP_PHYSICAL_FORMAT, PROP_STREAMS,
    SCOPE_GLOBAL, SCOPE_OUTPUT,
};

/// What the DAC receives: bits per sample and whether they are floating point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysicalFormat {
    pub bits: u8,
    pub float: bool,
}

fn first_output_stream(device_id: AudioDeviceID) -> Option<AudioObjectID> {
    get_vec::<AudioObjectID>(device_id, addr(PROP_STREAMS, SCOPE_OUTPUT))
        .first()
        .copied()
}

fn describe(format: &AudioStreamBasicDescription) -> Option<PhysicalFormat> {
    (format.format_id == AUDIO_FORMAT_LINEAR_PCM && format.bits_per_channel > 0).then(|| {
        PhysicalFormat {
            bits: format.bits_per_channel.min(64) as u8,
            float: format.format_flags & AUDIO_FORMAT_FLAG_IS_FLOAT != 0,
        }
    })
}

/// The format the first output stream runs at right now.
pub fn physical_format(device_id: AudioDeviceID) -> Option<PhysicalFormat> {
    let stream = first_output_stream(device_id)?;
    let format =
        get::<AudioStreamBasicDescription>(stream, addr(PROP_PHYSICAL_FORMAT, SCOPE_GLOBAL))?;
    describe(&format)
}

/// Ranks formats for bit-perfect playback by the integer precision they carry (32-bit float
/// holds 24 bits exactly), then integer over float at equal precision.
fn rank(format: &PhysicalFormat) -> (u8, bool) {
    let precision = if format.float {
        if format.bits >= 32 {
            24
        } else {
            0
        }
    } else {
        format.bits.min(32)
    };
    (precision, !format.float)
}

/// Picks the best mixable linear PCM physical format at `rate` matching `channels`.
/// Non-mixable formats (`kAudioFormatFlagIsNonMixable`) are skipped because `cpal` opens an
/// `AUHAL` client stream (`F32`/`I16`) that requires a mixable physical format and rejects
/// non-mixable 24/32-bit virtual stream formats on subsequent opens.
fn pick_best_mixable(
    available: &[AudioStreamRangedDescription],
    channels: u32,
    rate: f64,
) -> Option<(AudioStreamBasicDescription, PhysicalFormat)> {
    available
        .iter()
        .filter(|ranged| {
            ranged.format.channels_per_frame == channels
                && ranged.format.format_flags & AUDIO_FORMAT_FLAG_IS_NON_MIXABLE == 0
                && rate >= ranged.sample_rate_range.minimum - 0.5
                && rate <= ranged.sample_rate_range.maximum + 0.5
        })
        .filter_map(|ranged| describe(&ranged.format).map(|described| (ranged.format, described)))
        .max_by_key(|(_, described)| rank(described))
}

/// Switches the first output stream to the best mixable linear PCM format available at `rate`,
/// keeping its channel count. Only call this while holding exclusive access: the change affects
/// every app using the device. Returns the format now in use.
pub fn raise_physical_format(device_id: AudioDeviceID, rate: u32) -> Option<PhysicalFormat> {
    let stream = first_output_stream(device_id)?;
    let current =
        get::<AudioStreamBasicDescription>(stream, addr(PROP_PHYSICAL_FORMAT, SCOPE_GLOBAL))?;
    let available = get_vec::<AudioStreamRangedDescription>(
        stream,
        addr(PROP_AVAILABLE_PHYSICAL_FORMATS, SCOPE_GLOBAL),
    );
    let rate = f64::from(rate);
    let best = pick_best_mixable(&available, current.channels_per_frame, rate);
    if let (Some((mut format, described)), Some(now)) = (best, describe(&current)) {
        if rank(&described) > rank(&now) {
            format.sample_rate = rate;
            if !set(stream, addr(PROP_PHYSICAL_FORMAT, SCOPE_GLOBAL), &format) {
                eprintln!("Could not switch the DAC to {}-bit", described.bits);
            }
        }
    }
    physical_format(device_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_ranks_above_float_and_deeper_above_shallower() {
        let int16 = PhysicalFormat {
            bits: 16,
            float: false,
        };
        let int24 = PhysicalFormat {
            bits: 24,
            float: false,
        };
        let float32 = PhysicalFormat {
            bits: 32,
            float: true,
        };
        let int32 = PhysicalFormat {
            bits: 32,
            float: false,
        };
        assert!(rank(&int32) > rank(&int24));
        assert!(rank(&int24) > rank(&float32));
        assert!(rank(&float32) > rank(&int16));
    }

    #[test]
    fn skips_non_mixable_formats_that_cpal_cannot_drive() {
        let ranged = |bits: u32, flags: u32| AudioStreamRangedDescription {
            format: AudioStreamBasicDescription {
                format_id: AUDIO_FORMAT_LINEAR_PCM,
                format_flags: flags,
                channels_per_frame: 2,
                bits_per_channel: bits,
                ..AudioStreamBasicDescription::default()
            },
            sample_rate_range: super::super::ffi::AudioValueRange {
                minimum: 44_100.0,
                maximum: 192_000.0,
            },
        };
        let available = [
            ranged(24, 0x0C), // 24-bit mixable integer
            ranged(32, 0x0C | AUDIO_FORMAT_FLAG_IS_NON_MIXABLE), // 32-bit non-mixable integer
            ranged(24, 0x0C | AUDIO_FORMAT_FLAG_IS_NON_MIXABLE), // 24-bit non-mixable integer
        ];
        let (chosen, described) = pick_best_mixable(&available, 2, 96_000.0).unwrap();
        assert_eq!(chosen.format_flags & AUDIO_FORMAT_FLAG_IS_NON_MIXABLE, 0);
        assert_eq!(described, PhysicalFormat { bits: 24, float: false });
    }
}
