//! Per-device sound profiles follow the device actually playing: a hardware choice, or whatever
//! the system default is right now, so plugging in headphones brings their saved curve back.

use gpui_kit::Context;
use playhead_model::audio::equalizer;

use super::PlaybackStore;

impl PlaybackStore {
    /// The device a saved profile belongs to: the chosen device, or the live output when
    /// following the system default. `None` until the output has opened.
    fn profile_device(&self) -> Option<String> {
        if let Some(name) = self
            .output_device
            .as_deref()
            .filter(|name| !name.is_empty())
        {
            return Some(name.to_string());
        }
        Some(self.player.signal_path().output_device).filter(|live| !live.is_empty())
    }

    /// Loads the saved profile when the playing device changes. The first device seen after
    /// launch keeps the curve the app opened with, so unsaved edits are never replaced.
    pub(super) fn follow_device_profile(&mut self, cx: &mut Context<Self>) {
        let Some(device) = self.profile_device() else {
            return;
        };
        let previous = self.profile_device.replace(device.clone());
        if previous.is_none() || previous.as_deref() == Some(device.as_str()) {
            return;
        }
        let saved = self
            .shell(cx)
            .settings
            .playback
            .equalizer
            .device_profiles
            .contains_key(&device);
        if saved {
            self.edit_settings(cx, |playback| {
                if let Some(crossfeed) =
                    equalizer::load_device_profile(&mut playback.equalizer, &device)
                {
                    playback.crossfeed_enabled = crossfeed;
                }
            });
        }
    }

    /// A device the person picks loads its profile even before the output first opens.
    pub(super) fn choose_device_profile(&mut self, cx: &mut Context<Self>) {
        self.profile_device.get_or_insert_with(String::new);
        self.follow_device_profile(cx);
    }
}
