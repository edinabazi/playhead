//! What the equalizer's menu and warnings do: import an AutoEQ profile, save the curve for the
//! current output, and lower the preamp so the curve stops clipping.

use gpui_kit::{Context, PathPromptOptions};
use playhead_model::actions::Tone;
use playhead_model::audio::equalizer;

use super::SoundPanel;
use crate::features::player::eq;

impl SoundPanel {
    pub(super) fn import_autoeq(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import AutoEQ / EqualizerAPO .txt profile".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(selected))) = paths.await else {
                return;
            };
            let Some(path) = selected.into_iter().next() else {
                return;
            };
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "AutoEQ".into());
            let parsed = std::fs::read_to_string(&path)
                .map_err(|e| format!("Could not read file: {e}"))
                .and_then(|raw| equalizer::parse_autoeq_txt(&raw));
            let _ = this.update(cx, |this, cx| match parsed {
                Ok((preamp_db, bands)) => {
                    let count = bands.len();
                    this.selected_band = 0;
                    this.edit(cx, |eq| {
                        equalizer::apply_autoeq_profile(eq, name.clone(), preamp_db, bands);
                    });
                    this.library.update(cx, |lib, cx| {
                        lib.toast(
                            format!("Imported {name} ({count} filters)."),
                            Tone::Success,
                            cx,
                        )
                    });
                }
                Err(error) => {
                    this.library
                        .update(cx, |lib, cx| lib.toast_error(error, cx));
                }
            });
        })
        .detach();
    }

    pub(super) fn save_for_active_device(&mut self, cx: &mut Context<Self>) {
        let device_key = self.playback.read(cx).active_output_device_key();
        let crossfeed = self
            .library
            .read(cx)
            .shell()
            .settings
            .playback
            .crossfeed_enabled;
        self.edit(cx, |eq| {
            equalizer::save_device_profile(eq, &device_key, crossfeed)
        });
        self.library.update(cx, |lib, cx| {
            lib.toast(format!("Saved the EQ for {device_key}."), Tone::Success, cx)
        });
    }

    /// Lowers the preamp by the curve's peak, so its loudest point sits at 0 dB.
    pub(super) fn lower_preamp(&mut self, cx: &mut Context<Self>) {
        self.edit(cx, |settings| {
            let peak = eq::peak_db(settings);
            if peak > 0.0 {
                let lowered = ((settings.preamp_db - peak) * 10.0).floor() / 10.0;
                // The preamp alone: the preset and an AutoEQ profile's name stay.
                settings.preamp_db = equalizer::clamp_gain(lowered);
                settings.custom_preamp_db = settings.preamp_db;
            }
        });
    }
}
