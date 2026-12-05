//! Sound: how audio reaches the output. The hardware rows need Core Audio's HAL.

use gpui_kit::Context;
use playhead_core::resample::ResamplerQuality;

use super::{choose, position, toggle};
use crate::features::settings::dialog::SettingsDialog;
use crate::features::settings::rows::{section, segmented, switch, Section};

const QUALITY_WIDTH: f32 = 74.0;

pub fn sections(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Vec<Section> {
    let playback = this.saved(cx).playback.clone();
    let mut sections = Vec::new();
    if playhead_core::coreaudio_hal::is_supported() {
        let mut output = vec![
            switch(
                "exclusive-mode",
                "Exclusive mode",
                "Direct access to wired DACs; other apps go quiet while Playhead plays",
                playback.exclusive_mode,
                toggle(cx, |s, on| s.playback.exclusive_mode = on),
            )
            .also("hog bit-perfect dac"),
            switch(
                "auto-sample-rate",
                "Match sample rate",
                "Set a wired DAC to each track's own rate. Skipped on Bluetooth",
                playback.auto_sample_rate,
                toggle(cx, |s, on| s.playback.auto_sample_rate = on),
            )
            .also("sample-rate switching hz khz"),
        ];
        if playback.exclusive_mode {
            output.push(
                switch(
                    "dop-output",
                    "DSD as DoP",
                    "Send DSD untouched to DACs that decode DoP; volume and EQ don't apply",
                    playback.dop_output,
                    toggle(cx, |s, on| s.playback.dop_output = on),
                )
                .also("dsd dsf dff"),
            );
        }
        sections.push(section("Output", output));
    }
    let qualities = vec![ResamplerQuality::Standard, ResamplerQuality::High];
    sections.push(section(
        "Processing",
        vec![
            segmented(
                "resampler-quality",
                "Resampler quality",
                "How precisely rates are converted when they must be",
                ["Standard", "High"],
                position(&qualities, &playback.resampler_quality),
                QUALITY_WIDTH,
                choose(cx, qualities.clone(), |s, q| {
                    s.playback.resampler_quality = q
                }),
            )
            .also("sinc resampling"),
            switch(
                "memory-play",
                "Memory play",
                "Load local tracks into memory before they play",
                playback.memory_play,
                toggle(cx, |s, on| s.playback.memory_play = on),
            )
            .also("ram preload"),
        ],
    ));
    sections
}
