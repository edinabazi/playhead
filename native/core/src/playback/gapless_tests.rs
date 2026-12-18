//! Drive the real decoder, engine, ring and callback without opening a sound device.
use super::*;

const RATE: u32 = 48_000;
const JOIN: usize = 17_313;
const LENGTH: usize = 36_929;

fn wav(rate: u32, from: usize, to: usize) -> Vec<u8> {
    let len = ((to - from) * 2) as u32;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + len).to_le_bytes());
    bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    bytes.extend(rate.to_le_bytes());
    bytes.extend((rate * 2).to_le_bytes());
    bytes.extend(b"\x02\0\x10\0data");
    bytes.extend(len.to_le_bytes());
    for frame in from..to {
        let sample = ((frame as f64 * 0.131).sin() * 16_000.0) as i16;
        bytes.extend(sample.to_le_bytes());
    }
    bytes
}

fn player(rate: u32, len: usize) -> (Engine, CallbackState) {
    let shared = Arc::new(Shared::new());
    let mut engine = Engine::new(shared.clone(), Arc::new(CommandQueue::new()));
    let (samples, rx) = rtrb::RingBuffer::new(RATE as usize * 2 * CHANNELS);
    let (markers, marker_rx) = rtrb::RingBuffer::new(MARKER_CAPACITY);
    engine.preferred_output_device = Some("test".into());
    engine.output = Some(Output {
        stream: OutputStream::InMemory,
        samples,
        markers,
        written: 0,
        sample_rate: RATE,
        device_name: String::new(),
        device_id: None,
        running: false,
        hal_status: HalStatus::default(),
        dop: false,
        dop_failed_rate: None,
        _hog: None,
    });
    let state = CallbackState {
        shared,
        samples: rx,
        markers: marker_rx,
        consumed: 0,
        marker: None,
        generation: 0,
        ended: false,
        sample_rate: RATE as f64,
        scratch: vec![],
        dsp: DspChain::new(RATE as f64, DspSettings::default()),
        transport: 0.0,
        transport_step: 1.0 / (TRANSPORT_FADE_SECONDS * RATE as f64),
        dop: None,
    };
    let file = AudioFile::open_bytes(wav(rate, 0, len), Some("wav")).unwrap();
    engine.finish_load(file, true, 1, 0.0, None);
    engine.play();
    (engine, state)
}

fn queue(engine: &mut Engine, token: u64, rate: u32, start: usize, end: usize) {
    let path = std::env::temp_dir().join(format!(
        "playhead-{}-{:?}-{token}.wav",
        std::process::id(),
        thread::current().id()
    ));
    std::fs::write(&path, wav(rate, start, end)).unwrap();
    engine.handle(Command::QueueNext {
        path: path.clone(),
        token,
        fallback_duration: None,
        cue_start: None,
        cue_end: None,
    });
    std::fs::remove_file(path).unwrap();
}

fn fill(engine: &mut Engine) {
    for _ in 0..1000 {
        if !engine.wants_to_produce() {
            return;
        }
        engine.produce();
    }
    panic!("producer never went idle");
}

fn render(rate: u32, split: bool, join: usize, length: usize) -> Vec<f32> {
    let (mut engine, mut callback) = player(rate, if split { join } else { length });
    if split {
        queue(&mut engine, 2, rate, join, length);
    }
    let frames = (length as f64 * RATE as f64 / rate as f64).round() as usize;
    let mut pcm = Vec::new();
    for start in (0..frames).step_by(257) {
        fill(&mut engine);
        let block = (frames - start).min(257);
        callback.render(block, 0.0);
        pcm.extend_from_slice(&callback.scratch[..block * CHANNELS]);
        assert!(!callback.shared.starved.load(Ordering::Relaxed));
        let crossed =
            split && start + block > (join as f64 * RATE as f64 / rate as f64).round() as usize;
        assert_eq!(
            callback.shared.token.load(Ordering::Relaxed),
            if crossed { 2 } else { 1 }
        );
        engine.housekeeping();
    }
    assert_eq!(callback.consumed as usize, frames);
    fill(&mut engine);
    callback.render(1, 0.0);
    engine.housekeeping();
    assert!(callback.shared.track_ended.load(Ordering::Relaxed));
    assert_eq!(callback.consumed as usize, frames);
    pcm
}

#[test]
fn split_album_matches_single_file_at_native_rate() {
    let full = render(RATE, false, JOIN, LENGTH);
    let split = render(RATE, true, JOIN, LENGTH);
    assert!(full == split);
}

#[test]
fn split_album_matches_single_file_when_resampled() {
    let full = render(44_100, false, JOIN, LENGTH);
    let split = render(44_100, true, JOIN, LENGTH);
    let peak = full
        .iter()
        .zip(split)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert_eq!(peak, 0.0);
}

#[test]
fn seek_before_the_boundary_stays_on_the_audible_track() {
    let (mut engine, mut callback) = player(RATE, JOIN);
    queue(&mut engine, 2, RATE, JOIN, LENGTH);
    fill(&mut engine);
    callback.render(512, 0.0);
    engine.handle(Command::Seek(0.05));
    fill(&mut engine);
    callback.render(512, 0.0);
    assert_eq!(engine.track.as_ref().unwrap().token, 1);
    assert_eq!(callback.shared.token.load(Ordering::Relaxed), 1);
    assert_eq!(
        callback.shared.transition_pending.load(Ordering::Relaxed),
        0
    );
}

#[test]
fn short_tracks_can_chain_when_next_is_queued_after_the_callback_handoff() {
    let (mut engine, mut callback) = player(RATE, JOIN);
    queue(&mut engine, 2, RATE, JOIN, LENGTH);
    fill(&mut engine);
    callback.render(JOIN + 256, 0.0);
    engine.housekeeping();
    queue(&mut engine, 3, RATE, LENGTH, LENGTH + JOIN);
    fill(&mut engine);
    callback.render(LENGTH - JOIN, 0.0);
    assert_eq!(callback.shared.token.load(Ordering::Relaxed), 3);
    assert_eq!(callback.consumed as usize, LENGTH + 256);
}

#[test]
fn resampled_join_after_the_ring_wraps_matches_single_file() {
    let full = render(44_100, false, 140_321, 264_415);
    let split = render(44_100, true, 140_321, 264_415);
    assert!(full == split);
}

#[test]
fn changing_the_queue_discards_the_buffered_transition() {
    let (mut engine, mut callback) = player(RATE, JOIN);
    queue(&mut engine, 2, RATE, JOIN, LENGTH);
    fill(&mut engine);
    callback.render(512, 0.0);
    queue(&mut engine, 3, RATE, JOIN, LENGTH);
    fill(&mut engine);
    callback.render(512, 0.0);
    assert_eq!(callback.shared.token.load(Ordering::Relaxed), 1);
    assert_eq!(
        callback.shared.transition_pending.load(Ordering::Relaxed),
        0
    );
    callback.render(JOIN, 0.0);
    assert_eq!(callback.shared.token.load(Ordering::Relaxed), 3);
}

#[test]
fn a_track_shorter_than_the_crossfade_plays_in_full() {
    let (mut engine, mut callback) = player(RATE, RATE as usize);
    engine.handle(Command::SetCrossfade(0.5));
    queue(&mut engine, 2, RATE, 0, JOIN);
    fill(&mut engine);
    callback.render(RATE as usize, 0.0);
    assert_eq!(callback.shared.token.load(Ordering::Relaxed), 1);
    callback.render(JOIN, 0.0);
    assert_eq!(callback.shared.token.load(Ordering::Relaxed), 2);
    assert_eq!(callback.consumed as usize, RATE as usize + JOIN);
}
