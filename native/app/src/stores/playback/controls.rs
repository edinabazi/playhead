//! The playback store's controls that change settings rather than what plays: shuffle, repeat,
//! volume, mute, level meters, the Sound panel's settings and markers.

use gpui_kit::Context;
use playhead_model::queue;
use playhead_model::settings::{EqualizerSettings, PlaybackSettings, RepeatMode};

use super::PlaybackStore;

impl PlaybackStore {
    /// ⌘↑/⌘↓: by `offset` (0–1, up to 2 with boost).
    pub fn change_volume_by(&mut self, offset: f64, cx: &mut Context<Self>) {
        let volume = self.player.volume() + offset;
        self.set_volume(volume, cx);
    }

    /// M: a marker at the playhead, with its toast.
    pub fn add_marker(&mut self, cx: &mut Context<Self>) {
        let Some(track) = &self.track else { return };
        let status = self.status();
        if status.duration <= 0.0 {
            return;
        }
        let (id, time) = (track.id.clone(), status.position);
        crate::telemetry::track(
            &self.library,
            "marker_added",
            crate::telemetry::props([("kind", serde_json::Value::from("marker"))]),
            cx,
        );
        self.library.update(cx, |library, cx| {
            library.update(cx, |shell| {
                playhead_model::actions::add_marker(shell, &id, time)
            })
        });
    }

    /// 1–8: jumps instantly to hot cue `slot` if set, or drops it at the playhead if empty.
    pub fn trigger_hot_cue(&mut self, slot: u8, cx: &mut Context<Self>) {
        let Some(track) = &self.track else { return };
        let id = track.id.clone();
        let existing_time = {
            let library = self.library.read(cx);
            playhead_model::actions::hot_cue_at(library.shell().markers(&id), slot)
                .map(|marker| marker.time)
        };
        if let Some(time) = existing_time {
            self.seek_to(time, cx);
            return;
        }
        let status = self.status();
        if status.duration <= 0.0 {
            return;
        }
        let time = status.position;
        crate::telemetry::track(
            &self.library,
            "marker_added",
            crate::telemetry::props([("kind", serde_json::Value::from("hot_cue"))]),
            cx,
        );
        self.library.update(cx, |library, cx| {
            library.update(cx, |shell| {
                playhead_model::actions::set_hot_cue(shell, &id, slot, time)
            })
        });
    }

    /// ⌥1–⌥8: clears hot cue `slot` on the active track.
    pub fn clear_hot_cue(&mut self, slot: u8, cx: &mut Context<Self>) {
        let Some(track) = &self.track else { return };
        let id = track.id.clone();
        self.library.update(cx, |library, cx| {
            library.update(cx, |shell| {
                playhead_model::actions::clear_hot_cue(shell, &id, slot)
            })
        });
    }

    pub fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let session = &library.shell().settings.session;
        let shuffle = !session.shuffle_enabled;
        let ids: Vec<String> = session
            .queue
            .items
            .iter()
            .map(|item| item.track_id.clone())
            .collect();
        // Turning shuffle off needs no keys.
        let keys = if shuffle {
            library.store().shuffle_keys(&ids).unwrap_or_default()
        } else {
            Default::default()
        };
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| {
                shell.settings.session.shuffle_enabled = shuffle;
                queue::set_shuffle(&mut shell.settings.session.queue, shuffle, &keys);
            })
        });
    }

    pub fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| {
                let mode: RepeatMode = shell.settings.session.repeat_mode;
                shell.settings.session.repeat_mode = mode.next();
            })
        });
    }

    pub fn set_volume(&mut self, volume: f64, cx: &mut Context<Self>) {
        let settings = self.shell(cx).settings.sound();
        self.player.set_volume(volume, &settings);
        if self.player.is_muted() && volume > 0.0 {
            self.player.set_muted(false, &settings);
            self.cast_set_mute(false, cx);
        }
        self.cast_set_volume(self.player.volume().clamp(0.0, 1.0), cx);
        self.save_runtime(cx);
        cx.notify();
    }

    pub fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        let settings = self.shell(cx).settings.sound();
        let muted = !self.player.is_muted();
        self.player.set_muted(muted, &settings);
        self.cast_set_mute(muted, cx);
        self.save_runtime(cx);
        cx.notify();
    }

    pub fn toggle_levels(&mut self, cx: &mut Context<Self>) {
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| {
                let meters = &mut shell.settings.session.level_meters;
                meters.open = !meters.open;
            })
        });
    }

    /// Saves a change to the playback settings (equalizer, boost, speed) and applies it.
    pub fn edit_settings(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut PlaybackSettings),
    ) {
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| edit(&mut shell.settings.playback))
        });
        self.apply_settings(cx);
    }

    /// Applies an equalizer while a slider is dragged, without saving it.
    pub fn preview_equalizer(&mut self, equalizer: EqualizerSettings, cx: &mut Context<Self>) {
        let shell_settings = &self.shell(cx).settings;
        let mut settings = shell_settings.playback.clone();
        settings.equalizer = equalizer;
        let settings = shell_settings.appearance.tools.sound(&settings);
        self.player.apply_dsp(&settings);
    }

    /// Re-applies the equalizer when Settings turns it on or off.
    pub(super) fn tools_changed(&mut self, cx: &mut Context<Self>) {
        let equalizer = self.shell(cx).settings.appearance.tools.equalizer;
        if equalizer != self.equalizer_tool {
            self.equalizer_tool = equalizer;
            self.apply_settings(cx);
        }
    }

    /// Re-sends rate, volume, equalizer, crossfeed, and audiophile HAL config after settings change.
    pub fn apply_settings(&mut self, cx: &mut Context<Self>) {
        let settings = self.shell(cx).settings.sound();
        // Reapply the volume limit when boost turns off, without unmuting the player.
        let volume = self.player.volume();
        self.player.set_volume(volume, &settings);
        if self.player.volume() != volume {
            self.save_runtime(cx);
        }
        self.player
            .set_rate(settings.playback_rate, settings.preserve_pitch);
        self.player.set_crossfade(settings.crossfade_seconds);
        self.player.set_audiophile_config(&settings);
        cx.notify();
    }

    fn save_runtime(&mut self, cx: &mut Context<Self>) {
        let volume = self.player.volume();
        let muted = self.player.is_muted();
        self.runtime.volume = volume;
        self.runtime.muted = muted;
        let path = self.library.read(cx).paths().native_runtime();
        if let Err(error) = playhead_model::runtime::RuntimeState::update(&path, |rt| {
            rt.volume = volume;
            rt.muted = muted;
        }) {
            log::warn!("could not save the native runtime state: {error}");
        }
    }
}
