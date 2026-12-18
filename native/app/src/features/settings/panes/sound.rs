//! Sound: how audio reaches the output. The hardware rows need Core Audio's HAL.

use gpui_kit::{Context, SharedString};
use playhead_core::resample::ResamplerQuality;

use super::scanning::with_chips;
use super::{choose, position, toggle};
use crate::features::settings::dialog::SettingsDialog;
use crate::features::settings::rows::{button, section, segmented, switch, Item, Section};
use crate::widgets::chip::Chip;
use crate::widgets::ButtonVariant;

const QUALITY_WIDTH: f32 = 74.0;

pub fn sections(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Vec<Section> {
    let playback = this.saved(cx).playback.clone();
    let mut sections = Vec::new();
    let mut output = vec![device(this, cx)];
    if playhead_core::coreaudio_hal::is_supported() {
        let rate_subtitle = if playhead_core::coreaudio_hal::sample_rate_requires_exclusive() {
            "Set a wired DAC to each track's own rate (needs Exclusive mode). Skipped on Bluetooth"
        } else {
            "Set a wired DAC to each track's own rate. Skipped on Bluetooth"
        };
        output.extend([
            switch(
                "exclusive-mode",
                "Exclusive mode",
                "Direct access to wired DACs; other apps go quiet while Playhead plays",
                playback.exclusive_mode,
                toggle(cx, |s, on| s.playback.exclusive_mode = on),
            )
            .also("hog bit-perfect dac wasapi"),
            switch(
                "auto-sample-rate",
                "Match sample rate",
                rate_subtitle,
                playback.auto_sample_rate,
                toggle(cx, |s, on| s.playback.auto_sample_rate = on),
            )
            .also("sample-rate switching hz khz"),
        ]);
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
    }
    sections.push(section("Output", output));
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
    if let Some(profiles) = device_profiles(this, cx) {
        sections.push(profiles);
    }
    sections
}

/// The output device, as chips: the system's default, then each device by name. Wireless
/// speakers stay in the player's output button.
fn device(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Item {
    let playback = this.playback.read(cx);
    let selected = playback.selected_output_device().map(str::to_string);
    let names: Vec<String> = playback
        .output_devices()
        .iter()
        .map(|device| device.name.clone())
        .collect();
    let store = this.playback.clone();
    let choose = move |device: Option<String>| {
        let store = store.clone();
        move |_: &gpui_kit::ClickEvent, _: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
            let device = device.clone();
            store.update(cx, |store, cx| store.select_output_device(device, cx));
        }
    };
    let mut chips = vec![
        Chip::new("output-default", "System default", selected.is_none()).on_click(choose(None)),
    ];
    chips.extend(names.into_iter().map(|name| {
        let on = selected.as_deref() == Some(name.as_str());
        Chip::new(
            SharedString::from(format!("output-{name}")),
            name.clone(),
            on,
        )
        .on_click(choose(Some(name)))
    }));
    with_chips(
        "Output device",
        "Where Playhead plays. AirPlay and DLNA are in the player's output button",
        chips,
        None,
    )
    .also("speakers headphones dac interface")
}

/// The equalizer saved for each output (the Sound card's "Save for this output"), each with a
/// way to forget it. Nothing to show until one is saved.
fn device_profiles(this: &SettingsDialog, cx: &mut Context<SettingsDialog>) -> Option<Section> {
    let profiles = this.saved(cx).playback.equalizer.device_profiles.clone();
    if profiles.is_empty() {
        return None;
    }
    let items = profiles
        .into_iter()
        .map(|(device, profile)| {
            let name = profile
                .profile_name
                .clone()
                .unwrap_or(profile.preset.clone());
            let state = if profile.enabled { "on" } else { "off" };
            let entity = cx.entity();
            let forget = device.clone();
            button(
                SharedString::from(format!("eq-profile-{device}")),
                &device,
                &format!("{name}, EQ {state}"),
                "Forget",
                ButtonVariant::Danger,
                Box::new(move |_, _, cx| {
                    let forget = forget.clone();
                    entity.update(cx, |this, cx| {
                        this.set(cx, |s| {
                            s.playback.equalizer.device_profiles.remove(&forget);
                        })
                    });
                }),
            )
            .also("equalizer eq profile output")
        })
        .collect();
    Some(section("Equalizer for each output", items))
}
