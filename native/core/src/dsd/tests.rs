use super::filter::{design_taps, response_db};
use super::*;

/// Builds a DSF file. `channels[c]` holds channel `c`'s DSD bytes in MSB-first time order; they
/// are stored LSB-first (bit-reversed) as real DSF files are, in `block_size`-byte blocks.
fn build_dsf(dsd_rate: u32, channels: &[Vec<u8>], block_size: usize) -> Vec<u8> {
    let bytes_per_channel = channels[0].len();
    let blocks = bytes_per_channel.div_ceil(block_size);
    let data_bytes = blocks * block_size * channels.len();
    let total_dsd_samples = (bytes_per_channel * 8) as u64;
    let total_file_size = 28 + 52 + 12 + data_bytes as u64;
    let mut out = Vec::with_capacity(total_file_size as usize);
    out.extend_from_slice(b"DSD ");
    out.extend_from_slice(&28u64.to_le_bytes());
    out.extend_from_slice(&total_file_size.to_le_bytes());
    out.extend_from_slice(&0u64.to_le_bytes()); // no ID3
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&52u64.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes()); // version
    out.extend_from_slice(&0u32.to_le_bytes()); // format id = DSD raw
    out.extend_from_slice(&2u32.to_le_bytes()); // channel type
    out.extend_from_slice(&(channels.len() as u32).to_le_bytes());
    out.extend_from_slice(&dsd_rate.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes()); // LSB first
    out.extend_from_slice(&total_dsd_samples.to_le_bytes());
    out.extend_from_slice(&(block_size as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // reserved
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(12 + data_bytes as u64).to_le_bytes());
    for block in 0..blocks {
        for channel in channels {
            for i in block * block_size..(block + 1) * block_size {
                out.push(channel.get(i).map_or(0, |b| b.reverse_bits()));
            }
        }
    }
    out
}

/// Builds a DSDIFF file from per-channel MSB-first DSD bytes (stored byte-interleaved).
pub(crate) fn build_dff(dsd_rate: u32, channels: &[Vec<u8>]) -> Vec<u8> {
    let count = channels.len() as u16;
    let data_bytes = channels[0].len() * channels.len();
    let mut prop = Vec::new();
    prop.extend_from_slice(b"SND ");
    prop.extend_from_slice(b"FS  ");
    prop.extend_from_slice(&4u64.to_be_bytes());
    prop.extend_from_slice(&dsd_rate.to_be_bytes());
    prop.extend_from_slice(b"CHNL");
    prop.extend_from_slice(&(2 + 4 * u64::from(count)).to_be_bytes());
    prop.extend_from_slice(&count.to_be_bytes());
    for _ in 0..count {
        prop.extend_from_slice(b"C   ");
    }
    prop.extend_from_slice(b"CMPR");
    prop.extend_from_slice(&4u64.to_be_bytes());
    prop.extend_from_slice(b"DSD ");

    let frm8_payload_size = 4 + 12 + prop.len() as u64 + 12 + data_bytes as u64;
    let mut out = Vec::new();
    out.extend_from_slice(b"FRM8");
    out.extend_from_slice(&frm8_payload_size.to_be_bytes());
    out.extend_from_slice(b"DSD ");
    out.extend_from_slice(b"PROP");
    out.extend_from_slice(&(prop.len() as u64).to_be_bytes());
    out.extend_from_slice(&prop);
    out.extend_from_slice(b"DSD ");
    out.extend_from_slice(&(data_bytes as u64).to_be_bytes());
    for i in 0..channels[0].len() {
        for channel in channels {
            out.push(channel[i]);
        }
    }
    out
}

/// Encodes `signal` (one value per 1-bit sample) with a 2nd-order error-feedback sigma-delta
/// modulator (NTF = (1 − z⁻¹)²), packing bits MSB-first.
fn sigma_delta(signal: impl Iterator<Item = f64>) -> Vec<u8> {
    let (mut e1, mut e2) = (0.0f64, 0.0f64);
    let mut bytes = Vec::new();
    let (mut byte, mut bits) = (0u8, 0);
    for x in signal {
        let v = x - (2.0 * e1 - e2);
        let y = if v >= 0.0 { 1.0 } else { -1.0 };
        e2 = e1;
        e1 = y - v;
        byte = (byte << 1) | u8::from(y > 0.0);
        bits += 1;
        if bits == 8 {
            bytes.push(byte);
            (byte, bits) = (0, 0);
        }
    }
    bytes
}

fn tone(freq: f64, amplitude: f64, rate: f64, samples: usize) -> impl Iterator<Item = f64> {
    (0..samples)
        .map(move |n| amplitude * (2.0 * std::f64::consts::PI * freq * n as f64 / rate).sin())
}

/// Amplitude of the `freq` component of `samples` (exact for whole periods in the window).
fn amplitude_at(samples: &[f32], freq: f64, rate: f64) -> f64 {
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (n, &s) in samples.iter().enumerate() {
        let phase = 2.0 * std::f64::consts::PI * freq * n as f64 / rate;
        re += s as f64 * phase.cos();
        im += s as f64 * phase.sin();
    }
    2.0 * (re * re + im * im).sqrt() / samples.len() as f64
}

fn decode_all(mut dec: DsdDecoder) -> Vec<f32> {
    let mut all = Vec::new();
    let mut out = Vec::new();
    while dec.next_chunk(&mut out).unwrap().is_some() {
        all.extend_from_slice(&out);
    }
    all
}

#[test]
fn decodes_and_seeks_synthetic_dsf_silence_and_dc() {
    let dsf_silence = build_dsf(2_822_400, &[vec![0x69; 256], vec![0x69; 256]], 64);
    let mut dec = DsdDecoder::open_bytes(dsf_silence).unwrap();
    assert_eq!(dec.info.rate_label(), "DSD64");
    assert_eq!(dec.info.pcm_sample_rate, 88_200);
    assert_eq!(dec.info.channels, 2);
    let mut out = Vec::new();
    let frames = dec.next_chunk(&mut out).unwrap().unwrap();
    assert_eq!(frames, 64); // 256 bytes * 8 bits / 32
    let max_abs = out.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
    assert!(
        max_abs < 1e-3,
        "DSD silence should be near zero, got {max_abs}"
    );

    // All ones is full positive modulation: +1.0 once the window is inside the data.
    let dsf_dc = build_dsf(2_822_400, &[vec![0xFF; 256], vec![0xFF; 256]], 64);
    let mut dec_dc = DsdDecoder::open_bytes(dsf_dc).unwrap();
    dec_dc.next_chunk(&mut out).unwrap().unwrap();
    assert!((out[32 * 2] - 1.0).abs() < 1e-4, "got {}", out[32 * 2]);
    assert_eq!(dec_dc.seek(0.0).unwrap(), 0.0);
}

#[test]
fn every_dsd_rate_decimates_to_88_2_khz() {
    for (rate, label) in [
        (2_822_400, "DSD64"),
        (5_644_800, "DSD128"),
        (11_289_600, "DSD256"),
        (22_579_200, "DSD512"),
    ] {
        let dff = build_dff(rate, &[vec![0x69; 1024], vec![0x69; 1024]]);
        let mut dec = DsdDecoder::open_bytes(dff).unwrap();
        assert_eq!(dec.info.rate_label(), label);
        assert_eq!(dec.info.pcm_sample_rate, 88_200, "{label}");
        let frames = dec.next_chunk(&mut Vec::new()).unwrap().unwrap();
        assert_eq!(frames as u64, 1024 * 8 / (rate as u64 / 88_200), "{label}");
    }
    // The 48 kHz family lands on 96 kHz.
    assert_eq!(pcm_rate_for(3_072_000), 96_000);
    assert_eq!(pcm_rate_for(6_144_000), 96_000);
}

#[test]
fn decimation_filter_is_flat_to_20k_and_rejects_aliases_by_100_db() {
    for decimation in [32usize, 64, 128, 256] {
        let taps = design_taps(decimation);
        let fs = 88_200.0 * decimation as f64;
        let at = |hz: f64| response_db(&taps, hz / fs);
        for hz in [0.0, 1_000.0, 10_000.0, 15_000.0, 20_000.0] {
            assert!(
                at(hz).abs() <= 0.1,
                "D{decimation}: {hz} Hz at {:.4} dB",
                at(hz)
            );
        }
        for hz in [
            68_000.0, 68_200.0, 88_200.0, 100_000.0, 108_200.0, 176_400.0,
        ] {
            assert!(
                at(hz) <= -100.0,
                "D{decimation}: {hz} Hz at {:.1} dB",
                at(hz)
            );
        }
        // Everything that could fold into 0–20 kHz: k·88.2 kHz ± 20 kHz up to the 1-bit Nyquist.
        let mut worst = f64::NEG_INFINITY;
        let mut hz = 68_200.0;
        while hz < fs / 2.0 {
            worst = worst.max(at(hz));
            hz += if hz < 300_000.0 {
                250.0
            } else {
                2_000.0 * decimation as f64 / 32.0
            };
        }
        assert!(
            worst <= -100.0,
            "D{decimation}: stopband peak {worst:.1} dB"
        );
        if decimation == 32 {
            eprintln!(
                "DSD64 filter: 20k {:.4} dB, 44.1k {:.1} dB, 68k {:.1} dB, 88.2k {:.1} dB, \
                 100k {:.1} dB, stopband peak {worst:.1} dB",
                at(20_000.0),
                at(44_100.0),
                at(68_000.0),
                at(88_200.0),
                at(100_000.0)
            );
        }
    }
}

/// End to end through the bitstream: a full-scale 80 kHz tone would fold to 8.2 kHz at 88.2 kHz;
/// it must arrive more than 100 dB down, while a 1 kHz tone passes at its level.
#[test]
fn ultrasonic_content_does_not_alias_into_the_audio_band() {
    let fs = 2_822_400.0;
    let samples = (fs * 0.6) as usize;
    let encode = |freq: f64| sigma_delta(tone(freq, 0.5, fs, samples));
    // DFF stores MSB-first, DSF LSB-first: decode one tone through each.
    let alias_src = DsdDecoder::open_bytes(build_dff(2_822_400, &[encode(80_000.0)])).unwrap();
    let pass_src = DsdDecoder::open_bytes(build_dsf(2_822_400, &[encode(1_000.0)], 4096)).unwrap();
    let window = |pcm: &[f32]| pcm[64..64 + 44_100].to_vec(); // 0.5 s, whole periods
    let alias = amplitude_at(&window(&decode_all(alias_src)), 8_200.0, 88_200.0);
    let passed = amplitude_at(&window(&decode_all(pass_src)), 1_000.0, 88_200.0);
    let alias_db = 20.0 * (alias / 0.5).log10();
    let pass_db = 20.0 * (passed / 0.5).log10();
    eprintln!("80 kHz → 8.2 kHz alias: {alias_db:.1} dB; 1 kHz passband: {pass_db:.3} dB");
    assert!(alias_db <= -100.0, "alias at {alias_db:.1} dB");
    assert!(pass_db.abs() <= 0.1, "1 kHz at {pass_db:.3} dB");
}

#[test]
fn seeking_primes_the_filter_from_the_preceding_bitstream() {
    let dsf = build_dsf(2_822_400, &[vec![0xFF; 4096]], 4096);
    let mut dec = DsdDecoder::open_bytes(dsf).unwrap();
    let mut out = Vec::new();
    dec.seek(0.002).unwrap(); // frame 176, deep inside the data
    dec.next_chunk(&mut out).unwrap().unwrap();
    assert!(
        (out[0] - 1.0).abs() < 1e-4,
        "first sample after seek = {}",
        out[0]
    );
}

#[test]
fn chunked_decoding_matches_a_fresh_decode_after_seek() {
    let bytes: Vec<u8> = (0..20_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect();
    let file = build_dff(5_644_800, &[bytes]);
    let continuous = decode_all(DsdDecoder::open_bytes(file.clone()).unwrap());
    let mut dec = DsdDecoder::open_bytes(file).unwrap();
    let position = dec.seek(1500.0 / 88_200.0).unwrap();
    assert!((position * 88_200.0 - 1500.0).abs() < 1e-6);
    let mut out = Vec::new();
    dec.next_chunk(&mut out).unwrap();
    assert_eq!(&out[..], &continuous[1500..1500 + out.len()]);
}

fn dop_pattern(channel: usize, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i * 7 + channel * 101 + (i >> 8)) as u8)
        .collect()
}

fn check_dop_round_trip(file: Vec<u8>, dsd_rate: u32, bytes_per_channel: usize) {
    let mut dec = DsdDecoder::open_bytes(file).unwrap();
    dec.set_output(DsdOutput::Dop);
    assert_eq!(dec.sample_rate(), dsd_rate / 16);
    assert_eq!(dec.total_frames(), bytes_per_channel as u64 / 2);
    let samples = decode_all(dec);
    assert_eq!(samples.len(), bytes_per_channel); // 2 channels × bytes / 2 per frame
    for (frame, pair) in samples.as_chunks::<2>().0.iter().enumerate() {
        let marker = if frame % 2 == 0 {
            DOP_MARKER_FIRST
        } else {
            DOP_MARKER_SECOND
        };
        for (channel, &sample) in pair.iter().enumerate() {
            let expected = dop_pattern(channel, bytes_per_channel);
            let word = dop_word(marker, expected[frame * 2], expected[frame * 2 + 1]);
            let recovered = (sample * 8_388_608.0) as i32;
            assert_eq!(
                recovered,
                ((word << 8) as i32) >> 8,
                "frame {frame} ch {channel}"
            );
            assert_eq!(f32_to_dop_word(sample), word);
        }
    }
}

#[test]
fn dop_round_trips_dsf_lsb_first_and_dff_msb_first_across_chunks() {
    // 3000 frames: spans the 1024-frame chunk boundaries twice.
    let len = 6000;
    let channels = [dop_pattern(0, len), dop_pattern(1, len)];
    check_dop_round_trip(build_dsf(2_822_400, &channels, 4096), 2_822_400, len);
    check_dop_round_trip(build_dff(5_644_800, &channels), 5_644_800, len);
    let dff256 = DsdDecoder::open_bytes(build_dff(11_289_600, &channels)).unwrap();
    assert_eq!(dff256.info.dop_sample_rate(), 705_600);
}

#[test]
fn dop_markers_keep_alternating_across_seeks_and_into_silence() {
    let channels = [dop_pattern(0, 4000), dop_pattern(1, 4000)];
    let mut dec = DsdDecoder::open_bytes(build_dff(2_822_400, &channels)).unwrap();
    dec.set_output(DsdOutput::Dop);
    let mut out = Vec::new();
    dec.next_chunk(&mut out).unwrap(); // 1024 frames: last marker 0xFA
    dec.seek(0.001).unwrap();
    dec.next_chunk(&mut out).unwrap();
    assert_eq!(f32_to_dop_word(out[0]) >> 16, u32::from(DOP_MARKER_FIRST));
    assert_eq!(f32_to_dop_word(out[2]) >> 16, u32::from(DOP_MARKER_SECOND));
    let mut idle = Vec::new();
    dec.dop_silence(2, &mut idle); // continues after 1024 more frames: 0x05 then 0xFA
    assert_eq!(
        f32_to_dop_word(idle[0]),
        dop_word(DOP_MARKER_FIRST, 0x69, 0x69)
    );
    assert_eq!(
        f32_to_dop_word(idle[1]),
        dop_word(DOP_MARKER_FIRST, 0x69, 0x69)
    );
    assert_eq!(
        f32_to_dop_word(idle[2]),
        dop_word(DOP_MARKER_SECOND, 0x69, 0x69)
    );
}

#[test]
fn switching_output_keeps_the_position() {
    let channels = [vec![0x69u8; 8000]];
    let mut dec = DsdDecoder::open_bytes(build_dff(2_822_400, &channels)).unwrap();
    dec.seek(0.01).unwrap();
    dec.set_output(DsdOutput::Dop);
    assert!((dec.position_seconds() - 0.01).abs() < 1e-5);
    assert_eq!(dec.sample_rate(), 176_400);
    dec.set_output(DsdOutput::Pcm);
    assert!((dec.position_seconds() - 0.01).abs() < 1e-4);
}

/// Release-mode throughput check: `cargo test --release -p playhead-core dsd256_decimation_speed -- --ignored --nocapture`.
#[test]
#[ignore]
fn dsd256_decimation_speed() {
    let seconds = 10.0;
    let bytes_per_channel = (11_289_600.0 * seconds / 8.0) as usize;
    let noise: Vec<u8> = (0..bytes_per_channel)
        .map(|i| ((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as u8)
        .collect();
    let file = build_dsf(11_289_600, &[noise.clone(), noise], 4096);
    for (label, output) in [
        ("PCM 88.2k", DsdOutput::Pcm),
        ("DoP 705.6k", DsdOutput::Dop),
    ] {
        let mut dec = DsdDecoder::open_bytes(file.clone()).unwrap();
        dec.set_output(output);
        let start = std::time::Instant::now();
        let frames = decode_all(dec).len() / 2;
        let elapsed = start.elapsed().as_secs_f64();
        eprintln!(
            "DSD256 stereo → {label}: {frames} frames in {:.1} ms ({:.2}% of one core, {:.0}x realtime)",
            elapsed * 1000.0,
            elapsed / seconds * 100.0,
            seconds / elapsed
        );
    }
}
