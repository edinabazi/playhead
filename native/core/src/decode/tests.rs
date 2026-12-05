use super::test_media::{ogg_opus, ramp_index, ramp_wav, silent_mp3};
use super::*;

fn drain(file: &mut AudioFile) -> (usize, Vec<f32>) {
    let mut all = Vec::new();
    let mut buffer = Vec::new();
    let mut frames = 0;
    while let Some(n) = file.next_chunk(&mut buffer).unwrap() {
        frames += n;
        all.extend_from_slice(&buffer);
    }
    (frames, all)
}

#[test]
fn decodes_and_seeks_ogg_opus_in_memory() {
    let mut file = AudioFile::open_bytes(ogg_opus(0, 9_600), Some("opus")).unwrap();
    assert_eq!(file.sample_rate, 48_000);
    assert_eq!(file.channels, 2);
    assert_eq!(drain(&mut file).0, 9_600);
    let seeked = file.seek(0.1).unwrap();
    assert!((seeked - 0.1).abs() < 1e-9, "seeked to {seeked}");
    assert_eq!(drain(&mut file).0, 4_800);
}

#[test]
fn opus_drops_the_pre_skip_and_the_end_padding() {
    // 312 frames of pre-skip at the start; the last page's granule cuts 600 frames of padding.
    let mut file = AudioFile::open_bytes(ogg_opus(312, 9_000), Some("opus")).unwrap();
    let valid = 9_000 - 312;
    assert_eq!(file.num_frames, Some(valid));
    assert!((file.duration.unwrap() - valid as f64 / 48_000.0).abs() < 1e-9);
    assert_eq!(drain(&mut file).0, valid as usize);

    // Seeking counts from the first presented frame and stays exact.
    let seeked = file.seek(0.1).unwrap();
    assert!((seeked - 0.1).abs() < 1e-9, "seeked to {seeked}");
    assert_eq!(drain(&mut file).0, valid as usize - 4_800);
}

#[test]
fn mp3_seek_skips_every_packet_before_the_target() {
    let mut file = AudioFile::open_bytes(silent_mp3(40), Some("mp3")).unwrap();
    assert_eq!(file.sample_rate, 44_100);
    assert_eq!(drain(&mut file).0, 40 * 1152);
    // The demuxer rewinds several frames for the bit reservoir; none of them may leak out.
    for target in [0.5, 0.25, 0.75] {
        let seeked = file.seek(target).unwrap();
        assert!((seeked - target).abs() < 1e-9, "seeked to {seeked}");
        let expected = 40 * 1152 - (target * 44_100.0).round() as usize;
        assert_eq!(drain(&mut file).0, expected, "after seeking to {target}");
    }
}

#[test]
fn cue_bounds_start_at_the_first_frame_of_the_slice() {
    let rate = 8_000;
    let mut file = AudioFile::open_bytes(ramp_wav(rate, 3 * rate), Some("wav")).unwrap();
    file.set_cue_bounds(Some(1.0), Some(2.0));
    assert_eq!(file.position_seconds(), 0.0);
    assert!((file.duration.unwrap() - 1.0).abs() < 1e-9);
    let (frames, samples) = drain(&mut file);
    assert_eq!(frames, rate as usize);
    assert_eq!(ramp_index(samples[0]), rate);
    assert_eq!(ramp_index(*samples.last().unwrap()), 2 * rate - 1);

    // Seeks inside the slice are relative to its start.
    file.seek(0.5).unwrap();
    let mut buffer = Vec::new();
    file.next_chunk(&mut buffer).unwrap();
    assert_eq!(ramp_index(buffer[0]), rate + rate / 2);
}

#[test]
fn cue_bounds_without_an_end_run_to_the_end_of_the_file() {
    let rate = 8_000;
    let mut file = AudioFile::open_bytes(ramp_wav(rate, 3 * rate), Some("wav")).unwrap();
    file.set_cue_bounds(Some(2.5), None);
    assert!((file.duration.unwrap() - 0.5).abs() < 1e-9);
    let (frames, samples) = drain(&mut file);
    assert_eq!(frames, (rate / 2) as usize);
    assert_eq!(ramp_index(samples[0]), rate * 5 / 2);
}

#[test]
fn dsd_files_switch_to_dop_at_the_carrier_rate() {
    let bytes_per_channel = 2_822_400 / 8 / 10; // 0.1 s of DSD64
    let channels: Vec<Vec<u8>> = (0..2)
        .map(|c| {
            (0..bytes_per_channel)
                .map(|i| (i * 7 + c * 3) as u8)
                .collect()
        })
        .collect();
    let dff = crate::dsd::tests::build_dff(2_822_400, &channels);
    let mut file = AudioFile::open_bytes(dff, Some("dff")).unwrap();
    assert_eq!(file.sample_rate, 88_200);
    assert_eq!(file.dop_sample_rate(), Some(176_400));
    assert!(!file.is_dop());

    assert!(file.set_dop(true));
    assert!(file.is_dop());
    assert_eq!(file.sample_rate, 176_400);
    assert_eq!(file.num_frames, Some(17_640));
    let (frames, samples) = drain(&mut file);
    assert_eq!(frames, 17_640);
    for (frame, pair) in samples.as_chunks::<2>().0.iter().enumerate() {
        for (c, &sample) in pair.iter().enumerate() {
            let word = crate::dsd::f32_to_dop_word(sample);
            let marker = if frame % 2 == 0 { 0x05 } else { 0xFA };
            let bits = [channels[c][frame * 2], channels[c][frame * 2 + 1]];
            assert_eq!(
                word,
                (marker << 16) | (u32::from(bits[0]) << 8) | u32::from(bits[1])
            );
        }
    }

    let mut idle = Vec::new();
    assert!(file.fill_dop_silence(4, &mut idle));
    assert_eq!(idle.len(), 8);

    // Back to PCM at the same position.
    file.seek(0.05).unwrap();
    assert!(file.set_dop(false));
    assert_eq!(file.sample_rate, 88_200);
    assert!((file.position_seconds() - 0.05).abs() < 1e-6);
}

#[test]
fn pcm_files_have_no_dop_mode() {
    let mut file = AudioFile::open_bytes(ramp_wav(8_000, 800), Some("wav")).unwrap();
    assert_eq!(file.dop_sample_rate(), None);
    assert!(!file.set_dop(true));
    assert!(!file.fill_dop_silence(4, &mut Vec::new()));
    assert_eq!(file.sample_rate, 8_000);
}

#[test]
fn transcoding_to_wav_dithers_to_16_bits() {
    let dir = std::env::temp_dir().join(format!("playhead-wav-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("source.wav");
    let dest = dir.join("dest.wav");
    // A constant half-LSB signal: plain rounding would turn it into all zeros or all ones.
    let half_lsb = 0.5 / 32_767.0;
    let mut wav = ramp_wav(8_000, 8_000);
    for chunk in wav[44..].as_chunks_mut::<4>().0 {
        chunk.copy_from_slice(&(half_lsb as f32).to_le_bytes());
    }
    std::fs::write(&source, wav).unwrap();
    transcode_to_wav(&source, &dest).unwrap();
    let out = std::fs::read(&dest).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    let samples: Vec<i16> = out[44..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b))
        .collect();
    assert_eq!(samples.len(), 8_000);
    let mean = samples.iter().map(|&s| f64::from(s)).sum::<f64>() / samples.len() as f64;
    assert!((mean - 0.5).abs() < 0.05, "dithered mean {mean}");
    assert!(samples.iter().any(|&s| s != samples[0]), "no dither");
}
