//! Tiny synthetic media files for decoder tests.

fn ogg_crc(data: &[u8]) -> u32 {
    let mut crc = 0u32;
    for &byte in data {
        crc ^= u32::from(byte) << 24;
        for _ in 0..8 {
            if crc & 0x8000_0000 != 0 {
                crc = (crc << 1) ^ 0x04c1_1db7;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

fn ogg_page(header_type: u8, granule: u64, serial: u32, seq: u32, packets: &[&[u8]]) -> Vec<u8> {
    let mut lacing = Vec::new();
    let mut payload = Vec::new();
    for packet in packets {
        let mut remaining = packet.len();
        while remaining >= 255 {
            lacing.push(255u8);
            remaining -= 255;
        }
        lacing.push(remaining as u8);
        payload.extend_from_slice(packet);
    }
    let mut page = Vec::with_capacity(27 + lacing.len() + payload.len());
    page.extend_from_slice(b"OggS");
    page.push(0); // version
    page.push(header_type);
    page.extend_from_slice(&granule.to_le_bytes());
    page.extend_from_slice(&serial.to_le_bytes());
    page.extend_from_slice(&seq.to_le_bytes());
    page.extend_from_slice(&0u32.to_le_bytes()); // CRC placeholder
    page.push(lacing.len() as u8);
    page.extend_from_slice(&lacing);
    page.extend_from_slice(&payload);
    let crc = ogg_crc(&page);
    page[22..26].copy_from_slice(&crc.to_le_bytes());
    page
}

/// RFC 7845 Ogg/Opus stream: stereo, 48 kHz, ten 20 ms CELT silence packets (one per page),
/// with the given pre-skip and the last page's granule position (9600 = no end trimming).
pub(super) fn ogg_opus(pre_skip: u16, last_granule: u64) -> Vec<u8> {
    let serial = 0x1234_5678;
    let mut opus_head = b"OpusHead".to_vec();
    opus_head.push(1); // version
    opus_head.push(2); // channels
    opus_head.extend_from_slice(&pre_skip.to_le_bytes());
    opus_head.extend_from_slice(&48_000u32.to_le_bytes());
    opus_head.extend_from_slice(&[0, 0, 0]); // output gain, mapping family 0
    let mut opus_tags = b"OpusTags".to_vec();
    opus_tags.extend_from_slice(&4u32.to_le_bytes());
    opus_tags.extend_from_slice(b"test");
    opus_tags.extend_from_slice(&0u32.to_le_bytes());

    // A valid 20 ms fullband stereo CELT silence packet (TOC 0xFC + 2 bytes).
    let packet: [u8; 3] = [0xFC, 0xFF, 0xFE];
    let mut stream = Vec::new();
    stream.extend_from_slice(&ogg_page(0x02, 0, serial, 0, &[&opus_head]));
    stream.extend_from_slice(&ogg_page(0x00, 0, serial, 1, &[&opus_tags]));
    for i in 0..10u64 {
        let (flags, granule) = if i == 9 {
            (0x04, last_granule)
        } else {
            (0x00, (i + 1) * 960)
        };
        stream.extend_from_slice(&ogg_page(flags, granule, serial, 2 + i as u32, &[&packet]));
    }
    stream
}

/// Mono 32-bit float WAV whose frame `n` holds `n / 2^24` (exact in `f32`), so a decoded sample
/// names its own frame index.
pub(super) fn ramp_wav(sample_rate: u32, frames: u32) -> Vec<u8> {
    let data_len = frames * 4;
    let mut wav = b"RIFF".to_vec();
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&32u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for n in 0..frames {
        wav.extend_from_slice(&(n as f32 / 16_777_216.0).to_le_bytes());
    }
    wav
}

/// The frame index a `ramp_wav` sample encodes.
pub(super) fn ramp_index(sample: f32) -> u32 {
    (sample * 16_777_216.0).round() as u32
}

/// `count` silent MPEG-1 Layer III frames (44.1 kHz, 128 kbit/s, stereo, 1152 samples each,
/// empty granules), with no Xing/LAME header. From the third frame on, each frame's main data
/// starts 400 bytes back in the bit reservoir, so a seek must rewind to earlier frames.
pub(super) fn silent_mp3(count: usize) -> Vec<u8> {
    (0..count)
        .flat_map(|index| {
            let mut frame = vec![0u8; 417];
            frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
            if index >= 2 {
                frame[4] = (400u16 >> 1) as u8; // main_data_begin, 9 bits
            }
            frame
        })
        .collect()
}
