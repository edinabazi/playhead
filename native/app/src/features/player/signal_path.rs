//! Quiet "click-to-inspect" Signal Path popover opened by clicking the format caption on the
//! player's transport row. Shows the live chain from source file to hardware output without
//! adding extra chrome to the player.

use gpui_kit::{
    div, prelude::*, px, AnyElement, Context, Entity, EventEmitter, FontWeight, IntoElement,
    ParentElement, Render, Styled, Window,
};
use playhead_core::playback::{SignalPath, SignalQuality};
use playhead_model::format;

use crate::stores::PlaybackStore;
use crate::theme::{self, TextStyle, TypeStyled};
use crate::widgets::surface;

const WIDTH: f32 = 310.0;

pub enum SignalPathEvent {
    Close,
}

pub struct SignalPathPopover {
    playback: Entity<PlaybackStore>,
}

#[derive(Clone, PartialEq)]
struct SignalPathSnapshot {
    path: SignalPath,
    track_id: Option<String>,
    audio_format: Option<String>,
    bit_depth: Option<u8>,
    sample_rate_bits: Option<u64>,
    norm_active: bool,
    casting_label: Option<String>,
}

impl SignalPathSnapshot {
    fn of(playback: &PlaybackStore) -> Self {
        let track = playback.track();
        Self {
            path: playback.signal_path(),
            track_id: track.map(|t| t.id.clone()),
            audio_format: track.and_then(|t| t.audio_format.clone()),
            bit_depth: track.and_then(|t| t.bit_depth),
            sample_rate_bits: track.and_then(|t| t.sample_rate).map(f64::to_bits),
            norm_active: playback.normalization_active(),
            casting_label: playback.active_cast_label(),
        }
    }
}

impl EventEmitter<SignalPathEvent> for SignalPathPopover {}

impl SignalPathPopover {
    pub fn new(playback: Entity<PlaybackStore>, cx: &mut Context<Self>) -> Self {
        let mut last = SignalPathSnapshot::of(playback.read(cx));
        cx.observe(&playback, move |_, playback, cx| {
            let next = SignalPathSnapshot::of(playback.read(cx));
            if next != last {
                last = next;
                cx.notify();
            }
        })
        .detach();
        Self { playback }
    }

    fn stage(label: &'static str, detail: String, highlight: bool) -> AnyElement {
        div()
            .flex()
            .items_start()
            .gap(px(theme::SPACE_4))
            .child(
                div()
                    .mt(px(5.0))
                    .size(px(6.0))
                    .flex_none()
                    .rounded(px(theme::RADIUS_FULL))
                    .bg(if highlight {
                        theme::brand()
                    } else {
                        theme::muted()
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_style(TextStyle::Footnote)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::ink())
                            .child(label),
                    )
                    .child(
                        div()
                            .text_style(TextStyle::Caption)
                            .text_color(theme::muted())
                            .child(detail),
                    ),
            )
            .into_any_element()
    }
}

impl Render for SignalPathPopover {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let playback = self.playback.read(cx);
        let path = playback.signal_path();
        let track = playback.track();
        let norm_active = playback.normalization_active();
        let casting_label = playback.active_cast_label();

        let quality = if casting_label.is_some() {
            SignalQuality::Enhanced
        } else {
            path.quality(norm_active)
        };
        let (badge_label, badge_dot) = match quality {
            SignalQuality::BitPerfect => ("Bit-Perfect", theme::brand()),
            SignalQuality::Lossless => ("Lossless", theme::ink()),
            SignalQuality::Enhanced => ("Enhanced", theme::muted()),
        };

        let mut stages: Vec<AnyElement> = Vec::new();

        // 1. Source
        let source_detail = if let Some(track) = track {
            let fmt = track
                .audio_format
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("Audio");
            if path.is_dsd && path.dop_active {
                let dsd = path.dsd_rate_label.as_deref().unwrap_or("DSD");
                format!("{dsd} · native DSD, sent as DoP")
            } else if path.is_dsd {
                let dsd = path.dsd_rate_label.as_deref().unwrap_or("DSD");
                format!(
                    "{dsd} → {} PCM",
                    format::sample_rate(f64::from(path.source_sample_rate))
                )
            } else {
                let mut parts = vec![fmt.to_string()];
                if let Some(bits) = path.source_bit_depth.or(track.bit_depth) {
                    parts.push(format!("{bits}-bit"));
                }
                let sr = if path.source_sample_rate > 0 {
                    Some(f64::from(path.source_sample_rate))
                } else {
                    track.sample_rate
                };
                if let Some(sr) = sr.filter(|&r| r > 0.0) {
                    parts.push(format::sample_rate(sr));
                }
                parts.join(" · ")
            }
        } else {
            "No track loaded".into()
        };
        stages.push(Self::stage("Source", source_detail, quality == SignalQuality::BitPerfect));

        // 2. Memory buffer (only when active)
        if path.memory_buffered {
            stages.push(Self::stage(
                "Memory Play",
                "Read into RAM, so a slow disk can't cause dropouts".into(),
                true,
            ));
        }

        // 3. Resampler
        if casting_label.is_none() && path.source_sample_rate > 0 && path.output_sample_rate > 0 {
            let resampler_detail = if path.resampler_active
                || path.source_sample_rate != path.output_sample_rate
            {
                format!(
                    "{} → {} ({} sinc)",
                    format::sample_rate(f64::from(path.source_sample_rate)),
                    format::sample_rate(f64::from(path.output_sample_rate)),
                    path.resampler_quality.label()
                )
            } else {
                "Bit-exact bypass (native rate)".into()
            };
            stages.push(Self::stage(
                "Resampler",
                resampler_detail,
                !path.resampler_active && path.source_sample_rate == path.output_sample_rate,
            ));
        }

        // 4. DSP
        let mut dsp_parts = Vec::new();
        if path.eq_bands_active > 0 {
            dsp_parts.push(format!(
                "Parametric EQ ({} {})",
                path.eq_bands_active,
                if path.eq_bands_active == 1 { "band" } else { "bands" }
            ));
        }
        if path.crossfeed_active {
            dsp_parts.push("BS2B Crossfeed".into());
        }
        if norm_active {
            dsp_parts.push("Loudness normalisation".into());
        }
        if path.rate_changed {
            dsp_parts.push("Playback speed".into());
        }
        if path.volume_attenuated && casting_label.is_none() {
            dsp_parts.push("Digital volume attenuation".into());
        }
        if path.source_channels > 2 && casting_label.is_none() {
            dsp_parts.push(format!("{}-channel downmix to stereo", path.source_channels));
        }
        if path.crossfade_active {
            dsp_parts.push("Crossfading".into());
        }
        let dsp_detail = if path.dop_active {
            dsp_parts.clear();
            "Bypassed: DoP goes out untouched (no volume or EQ)".into()
        } else if dsp_parts.is_empty() {
            "Bypassed (unity gain)".into()
        } else {
            dsp_parts.join(" · ")
        };
        stages.push(Self::stage("DSP", dsp_detail, dsp_parts.is_empty()));

        // 5. Output
        let output_detail = match casting_label {
            Some(cast) => format!("Casting to {cast}"),
            None => output_detail(&path),
        };
        stages.push(Self::stage(
            "Output",
            output_detail,
            path.exclusive_mode || quality == SignalQuality::BitPerfect,
        ));

        surface::panel(div().id("signal-path-popover").relative().occlude().w(px(WIDTH)))
            .p(px(theme::SPACE_6))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(SignalPathEvent::Close)))
            .child(crate::window::native_layers::overlay_occluder(
                theme::SHADOW_OVERLAY_BLUR / 2.0,
                theme::SHADOW_OVERLAY_Y,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pb(px(theme::SPACE_4))
                    .mb(px(theme::SPACE_4))
                    .border_b_1()
                    .border_color(theme::hairline())
                    .child(
                        div()
                            .text_style(TextStyle::BodyMedium)
                            .text_color(theme::ink())
                            .child("Signal Path"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::SPACE_2))
                            .rounded(px(theme::RADIUS_FULL))
                            .bg(theme::wash_tint())
                            .px(px(theme::SPACE_3))
                            .py(px(theme::SPACE_1))
                            .child(
                                div()
                                    .size(px(6.0))
                                    .rounded(px(theme::RADIUS_FULL))
                                    .bg(badge_dot),
                            )
                            .child(
                                div()
                                    .text_style(TextStyle::Caption)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme::ink())
                                    .child(badge_label),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::SPACE_4))
                    .children(stages),
            )
    }
}

/// The output stage: device, rate, how it is reached and what format the DAC is fed.
fn output_detail(path: &SignalPath) -> String {
    let device = if path.output_device.is_empty() { "System Default" } else { &path.output_device };
    let mut tags = Vec::new();
    if path.output_sample_rate > 0 {
        tags.push(format::sample_rate(f64::from(path.output_sample_rate)));
    }
    if let Some(transport) = path.output_transport.label() {
        tags.push(format!("{transport} (shared)"));
    } else if path.exclusive_mode {
        tags.push("Exclusive".into());
    } else if path.exclusive_blocked {
        tags.push("Shared: another app has exclusive access".into());
    } else if playhead_core::coreaudio_hal::is_supported() {
        tags.push("Shared OS mixer".into());
    }
    match (path.output_bit_depth, path.float_output) {
        (Some(bits), false) => tags.push(format!("{bits}-bit integer to DAC")),
        (Some(bits), true) => tags.push(format!("{bits}-bit float to DAC")),
        (None, _) => {}
    }
    if path.dop_active {
        tags.push("DoP".into());
    }
    if path.os_processing {
        tags.push(if cfg!(target_os = "macos") {
            "macOS speaker processing".into()
        } else {
            "OS audio processing".into()
        });
    }
    format!("{device} · {}", tags.join(" · ")).trim_end_matches(" · ").to_string()
}
