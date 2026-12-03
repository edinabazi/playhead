//! Smoke test for the playback engine on the real default output device:
//! `cargo run -p playhead-core --example play -- <file>`. Plays almost silently.
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

use playhead_core::playback::{DspSettings, PlaybackEngine};

fn main() {
    let path = PathBuf::from(std::env::args().nth(1).expect("usage: play <file>"));
    let engine = PlaybackEngine::new().expect("engine");
    engine.set_dsp(DspSettings { volume: 0.001, processing_enabled: true, ..DspSettings::default() });
    let started = Instant::now();
    let report = |label: &str| {
        let status = engine.status();
        println!(
            "{:>6.2}s {label:<14} pos={:.3} dur={:.3} playing={} adv={:.2} buf={} ended={} peak={:.4} sr={} events={:?}",
            started.elapsed().as_secs_f64(),
            status.position,
            status.duration,
            status.playing,
            status.advancing,
            status.buffering,
            status.ended,
            status.peak_left,
            status.sample_rate,
            engine.take_events()
        );
    };
    engine.load(path, 1, 0.0, None);
    sleep(Duration::from_millis(200));
    report("loaded");
    engine.play();
    for _ in 0..4 {
        sleep(Duration::from_millis(500));
        report("playing");
    }
    engine.pause();
    sleep(Duration::from_millis(300));
    report("paused");
    sleep(Duration::from_millis(300));
    report("paused");
    engine.seek(10.0);
    sleep(Duration::from_millis(100));
    report("seeked 10");
    engine.play();
    sleep(Duration::from_millis(1000));
    report("after 1s");
    engine.set_rate(2.0, true);
    sleep(Duration::from_millis(1000));
    report("rate 2 pitch");
    engine.set_rate(0.5, false);
    sleep(Duration::from_millis(1000));
    report("rate .5 vari");
    engine.set_rate(1.0, true);
    engine.seek(18.5);
    for _ in 0..5 {
        sleep(Duration::from_millis(500));
        report("near end");
    }
    engine.play();
    sleep(Duration::from_millis(500));
    report("replay");
    engine.unload();
    sleep(Duration::from_millis(100));
    report("unloaded");
}
