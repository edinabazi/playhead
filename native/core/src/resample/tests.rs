use super::*;

#[test]
fn unity_ratio_is_bit_exact_passthrough() {
    let mut r = StreamResampler::with_ratio_quality(1.0, 2, 1.0, ResamplerQuality::High).unwrap();
    assert!(r.is_bypassed());
    let input = vec![0.123_456f32, -0.654_321, 0.5, -0.25];
    let mut out = Vec::new();
    r.process(&input, &mut out).unwrap();
    r.flush(&mut out).unwrap();
    assert_eq!(out, input);
}

#[test]
fn high_quality_resamples_44100_to_96000_cleanly() {
    let mut r =
        StreamResampler::with_ratio_quality(96_000.0 / 44_100.0, 2, 1.0, ResamplerQuality::High)
            .unwrap();
    assert!(!r.is_bypassed());
    let frames = 4410;
    let mut input = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let s = (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 44_100.0).sin() * 0.5;
        input.push(s);
        input.push(s);
    }
    let mut out = Vec::new();
    r.process(&input, &mut out).unwrap();
    r.flush(&mut out).unwrap();
    let out_frames = out.len() / 2;
    assert!(
        (out_frames as isize - 9600).abs() <= 4,
        "got {out_frames} frames"
    );
}

/// Resamples a 0.5-amplitude sine at `freq` Hz (whole Hz) from `input_rate` to `output_rate`, and
/// returns the amplitude of the `probe` Hz component over exactly one second of steady-state
/// output (so every whole-Hz tone has whole periods and no leakage), in dB relative to 0.5.
fn probe_db(
    mut resampler: StreamResampler,
    input_rate: u32,
    output_rate: u32,
    freq: u32,
    probe: u32,
) -> f64 {
    let input: Vec<f32> = (0..input_rate as usize * 3 / 2)
        .map(|n| {
            let phase = (n as u64 * freq as u64 % input_rate as u64) as f64 / input_rate as f64;
            (0.5 * (2.0 * std::f64::consts::PI * phase).sin()) as f32
        })
        .collect();
    let mut out = Vec::new();
    for chunk in input.chunks(4096) {
        resampler.process(chunk, &mut out).unwrap();
    }
    let window = &out[output_rate as usize / 4..output_rate as usize / 4 + output_rate as usize];
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (n, &s) in window.iter().enumerate() {
        let phase = (n as u64 * probe as u64 % output_rate as u64) as f64 / output_rate as f64;
        let angle = 2.0 * std::f64::consts::PI * phase;
        re += s as f64 * angle.cos();
        im += s as f64 * angle.sin();
    }
    let amplitude = 2.0 * (re * re + im * im).sqrt() / window.len() as f64;
    20.0 * (amplitude / 0.5).max(1e-12).log10()
}

/// Where a tone at `freq` lands after sampling at `rate`.
fn folded(freq: u32, rate: u32) -> u32 {
    let f = freq % rate;
    f.min(rate - f)
}

/// Passband droop at 20 kHz and the worst alias landing in 0–20 kHz, for `input_rate` → 44.1 kHz.
fn downsampling_response(make: impl Fn(f64) -> StreamResampler, input_rate: u32) -> (f64, f64) {
    let out_rate = 44_100;
    let ratio = out_rate as f64 / input_rate as f64;
    let droop = probe_db(make(ratio), input_rate, out_rate, 20_000, 20_000);
    let mut worst_alias = f64::NEG_INFINITY;
    let mut freq = 24_100;
    while freq < input_rate / 2 {
        let lands = folded(freq, out_rate);
        if lands <= 20_000 {
            worst_alias = worst_alias.max(probe_db(make(ratio), input_rate, out_rate, freq, lands));
        }
        freq += if freq < 30_000 { 700 } else { 9_100 };
    }
    (droop, worst_alias)
}

#[test]
fn standard_quality_downsamples_flat_and_alias_free() {
    for input_rate in [96_000, 192_000, 352_800] {
        let make = |ratio| {
            StreamResampler::with_ratio_quality(ratio, 1, 1.0, ResamplerQuality::Standard).unwrap()
        };
        let (droop, alias) = downsampling_response(make, input_rate);
        eprintln!("Standard {input_rate}→44100: 20 kHz {droop:+.3} dB, worst alias {alias:.1} dB");
        assert!(droop.abs() <= 0.1, "{input_rate}: 20 kHz at {droop:.3} dB");
        assert!(alias <= -100.0, "{input_rate}: alias at {alias:.1} dB");
    }
}

#[test]
fn high_quality_downsamples_flatter_and_cleaner() {
    for input_rate in [96_000, 192_000] {
        let make = |ratio| {
            StreamResampler::with_ratio_quality(ratio, 1, 1.0, ResamplerQuality::High).unwrap()
        };
        let (droop, alias) = downsampling_response(make, input_rate);
        eprintln!("High {input_rate}→44100: 20 kHz {droop:+.4} dB, worst alias {alias:.1} dB");
        assert!(droop.abs() <= 0.01, "{input_rate}: 20 kHz at {droop:.4} dB");
        assert!(alias <= -120.0, "{input_rate}: alias at {alias:.1} dB");
    }
}

#[test]
fn upsampling_keeps_20k_flat_and_rejects_images() {
    for quality in [ResamplerQuality::Standard, ResamplerQuality::High] {
        for output_rate in [48_000, 96_000] {
            let ratio = output_rate as f64 / 44_100.0;
            let make = || StreamResampler::with_ratio_quality(ratio, 1, 1.0, quality).unwrap();
            let flat = probe_db(make(), 44_100, output_rate, 20_000, 20_000);
            // A 20 kHz tone's first image sits at 44.1 − 20 = 24.1 kHz.
            let image = probe_db(make(), 44_100, output_rate, 20_000, 24_100);
            eprintln!("{quality:?} 44100→{output_rate}: 20 kHz {flat:+.4} dB, image {image:.1} dB");
            assert!(
                flat.abs() <= 0.1,
                "{quality:?} {output_rate}: 20 kHz at {flat:.3} dB"
            );
            assert!(
                image <= -100.0,
                "{quality:?} {output_rate}: image at {image:.1} dB"
            );
        }
    }
}

/// Release-mode cost check: `cargo test --release -p playhead-core resampler_speed -- --ignored --nocapture`.
#[test]
#[ignore]
fn resampler_speed() {
    for quality in [ResamplerQuality::Standard, ResamplerQuality::High] {
        for input_rate in [48_000u32, 96_000, 192_000, 352_800] {
            let seconds = 5.0;
            let input = vec![0.25f32; (input_rate as f64 * seconds) as usize * 2];
            let mut r = StreamResampler::new(input_rate, 44_100, 2, 1.0).unwrap();
            if quality == ResamplerQuality::High {
                r = StreamResampler::with_ratio_quality(
                    44_100.0 / input_rate as f64,
                    2,
                    1.0,
                    quality,
                )
                .unwrap();
            }
            let mut out = Vec::new();
            let start = std::time::Instant::now();
            for chunk in input.chunks(8192) {
                r.process(chunk, &mut out).unwrap();
            }
            let elapsed = start.elapsed().as_secs_f64();
            eprintln!(
                "{quality:?} stereo {input_rate}→44100: {:.2}% of one core",
                elapsed / seconds * 100.0
            );
        }
    }
}
