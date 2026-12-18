//! Network playback helpers for `PlaybackStore`:
//! 1. Temporary local staging copies (`PlaybackCopies`) when direct playback from a mounted
//!    SMB/NFS/external drive fails.
//! 2. DLNA/UPnP and AirPlay casting discovery and remote playback control.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{Bounds, Context, Pixels};
use playhead_core::cast::{self, CastDevice, CastTrackMeta};
use playhead_core::playback::{self as core_playback, OutputDeviceInfo};
use playhead_model::actions::Tone;
use playhead_model::network::smb;
use playhead_model::player::PlayerStatus;
use playhead_model::records::LibraryTrack;
use playhead_model::runtime::RuntimeState;

use crate::platform::airplay;

use super::PlaybackStore;

const DISCOVER_TIMEOUT: Duration = Duration::from_secs(2);

impl PlaybackStore {
    pub fn cast_devices(&self) -> &[CastDevice] {
        &self.cast_devices
    }

    pub fn output_devices(&self) -> &[OutputDeviceInfo] {
        &self.output_devices
    }

    pub fn selected_output_device(&self) -> Option<&str> {
        self.output_device.as_deref()
    }

    /// Refreshes the list of local CoreAudio / OS hardware output devices on a background thread.
    pub fn refresh_output_devices(&mut self, cx: &mut Context<Self>) {
        let task = cx
            .background_executor()
            .spawn(async move { core_playback::list_output_devices() });
        self._output_scan_task = Some(cx.spawn(async move |this, cx| {
            let devices = task.await;
            let _ = this.update(cx, |this, cx| {
                this.output_devices = devices;
                cx.notify();
            });
        }));
    }

    /// Selects a local hardware output device (`None` = system default), persists the choice, and
    /// applies the saved sound profile for the device that ends up playing.
    pub fn select_output_device(&mut self, device: Option<String>, cx: &mut Context<Self>) {
        crate::telemetry::track(
            &self.library,
            "output_device_changed",
            crate::telemetry::props([("custom_device", serde_json::Value::Bool(device.is_some()))]),
            cx,
        );
        self.output_device = device.clone();
        self.runtime.output_device = device.clone();
        self.player.set_output_device(device.clone());
        let path = self.library.read(cx).paths().native_runtime();
        if let Err(error) = RuntimeState::update(&path, |rt| rt.output_device = device.clone()) {
            log::warn!("could not save output device: {error}");
        }
        self.choose_device_profile(cx);
        if self.is_casting() {
            self.select_cast_device(None, cx);
        } else {
            cx.notify();
        }
    }

    pub fn active_cast_device(&self) -> Option<&CastDevice> {
        self.cast_device.as_ref()
    }

    pub fn is_casting(&self) -> bool {
        self.cast_airplay || self.cast_device.is_some()
    }

    pub fn is_airplay_active(&self) -> bool {
        self.cast_airplay
    }

    pub fn active_cast_label(&self) -> Option<String> {
        if self.cast_airplay {
            Some("AirPlay".to_string())
        } else {
            self.cast_device.as_ref().map(|d| d.name().to_string())
        }
    }

    pub fn is_discovering_cast(&self) -> bool {
        self.cast_discovering
    }

    /// Scans the LAN for DLNA/UPnP (and on non-macOS, AirPlay) speakers on a background thread.
    pub fn discover_cast_devices(&mut self, cx: &mut Context<Self>) {
        if self.cast_discovering {
            return;
        }
        self.cast_discovering = true;
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { cast::discover_devices(DISCOVER_TIMEOUT) });
        self._cast_discover_task = Some(cx.spawn(async move |this, cx| {
            let devices = task.await;
            let _ = this.update(cx, |this, cx| {
                this.cast_devices = devices;
                this.cast_discovering = false;
                cx.notify();
            });
        }));
    }

    /// Activates native macOS AirPlay 2 output (`AVPlayer`) and opens macOS's `AVRoutePickerView`
    /// popover anchored to the cast button.
    pub fn activate_native_airplay(&mut self, anchor: Bounds<Pixels>, cx: &mut Context<Self>) {
        if !airplay::is_supported() {
            return;
        }
        if self.cast_airplay {
            airplay::open_picker(anchor);
            return;
        }
        let position = self.status().position;
        let was_playing = self.is_playing();
        let current_track = self.track.clone();

        if self.cast_device.take().is_some() {
            let session = self.cast_session.clone();
            cx.background_executor()
                .spawn(async move {
                    if let Ok(mut guard) = session.lock() {
                        guard.select(None);
                    }
                })
                .detach();
        }
        self.player.pause();
        self.cast_airplay = true;
        crate::telemetry::track(
            &self.library,
            "cast_started",
            crate::telemetry::props([("kind", serde_json::Value::from("airplay"))]),
            cx,
        );
        self.cast_playing = was_playing;
        self.error = None;

        if let Some(track) = current_track {
            let headers = self.library.read(cx).auth_headers_for_url(&track.path);
            self.airplay_load_track(&track, headers, position, was_playing, cx);
        } else {
            self.cast_status = PlayerStatus::default();
        }
        airplay::open_picker(anchor);
        self.wake_poll(cx);
        cx.notify();
    }

    pub(super) fn airplay_load_track(
        &mut self,
        track: &LibraryTrack,
        headers: Vec<(String, String)>,
        start_seconds: f64,
        autoplay: bool,
        cx: &mut Context<Self>,
    ) {
        self.clear_airplay_wav();
        let source = resolve_source_path(&track.path);
        let volume = self.player.volume().clamp(0.0, 1.0) as f32;
        let muted = self.player.is_muted();
        self.cast_playing = autoplay;
        self.cast_status = PlayerStatus {
            track_id: Some(track.id.clone()),
            position: start_seconds,
            duration: track.duration,
            playing: autoplay,
            buffering: autoplay,
            ..PlayerStatus::default()
        };
        if !playhead_core::stream::is_http_url(&source) && needs_airplay_wav(&source) {
            let src_path = PathBuf::from(&source);
            let dest_path = std::env::temp_dir()
                .join("playhead-airplay-wav")
                .join(format!("{}.wav", std::process::id()));
            let expected_id = track.id.clone();
            let task = cx.background_executor().spawn({
                let dest = dest_path.clone();
                async move {
                    playhead_core::decode::transcode_to_wav(&src_path, &dest)
                        .map(|()| dest)
                        .map_err(|e| e.to_string())
                }
            });
            self._airplay_transcode_task = Some(cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |this, cx| {
                    if !this.cast_airplay
                        || this.track.as_ref().is_none_or(|t| t.id != expected_id)
                    {
                        if let Ok(path) = result {
                            let _ = std::fs::remove_file(path);
                        }
                        return;
                    }
                    match result {
                        Ok(wav_path) => {
                            let wav_str = wav_path.to_string_lossy().into_owned();
                            this.airplay_wav_path = Some(wav_path);
                            if let Err(err) =
                                airplay::load(&wav_str, &[], start_seconds, autoplay, volume, muted)
                            {
                                this.cast_playing = false;
                                this.cast_status.playing = false;
                                this.cast_status.buffering = false;
                                this.error = Some(format!("Casting failed: {err}"));
                            }
                        }
                        Err(err) => {
                            this.cast_playing = false;
                            this.cast_status.playing = false;
                            this.cast_status.buffering = false;
                            this.error = Some(format!("Casting failed: {err}"));
                        }
                    }
                    this.wake_poll(cx);
                    cx.notify();
                });
            }));
            self.wake_poll(cx);
            return;
        }
        if let Err(err) = airplay::load(&source, &headers, start_seconds, autoplay, volume, muted) {
            self.cast_playing = false;
            self.cast_status.playing = false;
            self.cast_status.buffering = false;
            self.error = Some(format!("Casting failed: {err}"));
        }
        self.wake_poll(cx);
    }

    fn clear_airplay_wav(&mut self) {
        self._airplay_transcode_task = None;
        if let Some(path) = self.airplay_wav_path.take() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Switches audio output between local speakers (`None`) and a DLNA/network speaker (`Some`).
    pub fn select_cast_device(&mut self, device: Option<CastDevice>, cx: &mut Context<Self>) {
        if device.is_none() && !self.cast_airplay && self.cast_device.is_none() {
            return;
        }
        if device.is_some() && !self.cast_airplay && self.cast_device == device {
            return;
        }
        let session = self.cast_session.clone();
        let selected = device.clone();
        let position = self.status().position;
        let was_playing = self.is_playing();
        let current_track = self.track.clone();

        if self.cast_airplay {
            self.clear_airplay_wav();
            airplay::stop();
            self.cast_airplay = false;
        }
        self.cast_device = device;
        self.cast_playing = false;
        self.error = None;

        if selected.is_some() {
            // Pause local output when switching to a network receiver.
            self.player.pause();
            crate::telemetry::track(
                &self.library,
                "cast_started",
                crate::telemetry::props([("kind", serde_json::Value::from("dlna"))]),
                cx,
            );
        }

        if let Some(track) = current_track {
            if let Some(ref target) = self.cast_device {
                let name = target.name().to_string();
                self.library.update(cx, |lib, cx| {
                    lib.toast(format!("Casting to {name}"), Tone::Info, cx)
                });
                self.cast_select_and_play(selected, &track, position, cx);
            } else {
                // Stop remote session and resume local playback from the current position.
                cx.background_executor()
                    .spawn(async move {
                        if let Ok(mut guard) = session.lock() {
                            guard.select(None);
                        }
                    })
                    .detach();
                self.cast_status = PlayerStatus::default();
                let headers = self.library.read(cx).auth_headers_for_url(&track.path);
                self.player
                    .load_with_headers(&track, headers, position, was_playing);
                self.wake_poll(cx);
            }
        } else {
            self.cast_status = PlayerStatus::default();
            cx.background_executor()
                .spawn(async move {
                    if let Ok(mut guard) = session.lock() {
                        guard.select(selected);
                    }
                })
                .detach();
        }
        cx.notify();
    }

    /// Selects `selected` on the session and immediately casts `track` in one serialized task so
    /// `cast_track` never races ahead of `select`.
    fn cast_select_and_play(
        &mut self,
        selected: Option<CastDevice>,
        track: &LibraryTrack,
        start_seconds: f64,
        cx: &mut Context<Self>,
    ) {
        let session = self.cast_session.clone();
        let source = resolve_source_path(&track.path);
        let meta = CastTrackMeta {
            title: track.display_title().to_string(),
            artist: track.display_artist().to_string(),
            album: track.album.clone().unwrap_or_default(),
            duration: track.duration,
        };
        self.cast_playing = true;
        self.cast_status = PlayerStatus {
            position: start_seconds,
            duration: track.duration,
            playing: true,
            ..PlayerStatus::default()
        };
        self.wake_poll(cx);
        let task = cx.background_executor().spawn(async move {
            let Ok(mut guard) = session.lock() else {
                return Err("Cast session unavailable".to_string());
            };
            guard.select(selected);
            guard
                .cast_track(&source, &meta, start_seconds)
                .map_err(|e| e.to_string())
        });
        self._cast_cmd_task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = result {
                    this.cast_playing = false;
                    this.cast_status.playing = false;
                    this.error = Some(format!("Casting failed: {error}"));
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn cast_current_track(
        &mut self,
        track: &LibraryTrack,
        start_seconds: f64,
        cx: &mut Context<Self>,
    ) {
        if self.cast_device.is_none() {
            return;
        }
        let session = self.cast_session.clone();
        let source = resolve_source_path(&track.path);
        let meta = CastTrackMeta {
            title: track.display_title().to_string(),
            artist: track.display_artist().to_string(),
            album: track.album.clone().unwrap_or_default(),
            duration: track.duration,
        };
        self.cast_playing = true;
        self.cast_status = PlayerStatus {
            position: start_seconds,
            duration: track.duration,
            playing: true,
            ..PlayerStatus::default()
        };
        self.wake_poll(cx);
        let task = cx.background_executor().spawn(async move {
            let Ok(mut guard) = session.lock() else {
                return Err("Cast session unavailable".to_string());
            };
            guard
                .cast_track(&source, &meta, start_seconds)
                .map_err(|e| e.to_string())
        });
        self._cast_cmd_task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = result {
                    this.cast_playing = false;
                    this.cast_status.playing = false;
                    this.error = Some(format!("Casting failed: {error}"));
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn cast_toggle(&mut self, cx: &mut Context<Self>) {
        let next_playing = !self.cast_playing;
        self.cast_playing = next_playing;
        self.cast_status.playing = next_playing;
        if self.cast_airplay {
            if next_playing {
                airplay::play();
            } else {
                airplay::pause();
            }
            self.wake_poll(cx);
            cx.notify();
            return;
        }
        let session = self.cast_session.clone();
        cx.background_executor()
            .spawn(async move {
                if let Ok(guard) = session.lock() {
                    let _ = if next_playing {
                        guard.play()
                    } else {
                        guard.pause()
                    };
                }
            })
            .detach();
        self.wake_poll(cx);
        cx.notify();
    }

    pub(super) fn cast_seek(&mut self, seconds: f64, cx: &mut Context<Self>) {
        self.cast_status.position = seconds.max(0.0);
        if self.cast_airplay {
            airplay::seek(seconds);
            return;
        }
        let session = self.cast_session.clone();
        cx.background_executor()
            .spawn(async move {
                if let Ok(guard) = session.lock() {
                    let _ = guard.seek(seconds);
                }
            })
            .detach();
    }

    pub(super) fn cast_set_volume(&self, volume: f64, cx: &mut Context<Self>) {
        if self.cast_airplay {
            airplay::set_volume(volume as f32);
            return;
        }
        if self.cast_device.is_none() {
            return;
        }
        let session = self.cast_session.clone();
        cx.background_executor()
            .spawn(async move {
                if let Ok(guard) = session.lock() {
                    let _ = guard.set_volume(volume);
                }
            })
            .detach();
    }

    pub(super) fn cast_set_mute(&self, muted: bool, cx: &mut Context<Self>) {
        if self.cast_airplay {
            airplay::set_muted(muted);
            return;
        }
        if self.cast_device.is_none() {
            return;
        }
        let session = self.cast_session.clone();
        cx.background_executor()
            .spawn(async move {
                if let Ok(guard) = session.lock() {
                    let _ = guard.set_mute(muted);
                }
            })
            .detach();
    }

    /// Attempts temporary local staging copy recovery when direct playback of a local/mounted
    /// network drive file fails. Returns `true` if recovery was initiated.
    pub(super) fn try_staged_copy_recovery(
        &mut self,
        failed_track_id: &str,
        original_error: String,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.copy_attempted {
            return false;
        }
        let Some(track) = self.track.clone() else {
            return false;
        };
        if track.id != failed_track_id || track.is_remote() {
            return false;
        }
        let source_path = if smb::is_smb_url(&track.path) {
            match smb::resolve_mounted_path(&track.path) {
                Some(p) => p,
                None => return false,
            }
        } else {
            PathBuf::from(&track.path)
        };
        self.copy_attempted = true;
        if let Some(prev) = self.copy_cancel.take() {
            prev.store(true, Ordering::Relaxed);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.copy_cancel = Some(cancel.clone());
        let copies = self.copies.clone();
        let resume_pos = self.player.status().position;
        let autoplay = self.player.is_autoplay();
        let expected_id = track.id.clone();

        let task = cx
            .background_executor()
            .spawn(async move { copies.prepare(&source_path, &cancel) });
        self._copy_task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.track.as_ref().is_none_or(|t| t.id != expected_id) {
                    return;
                }
                match result {
                    Ok(staged_path) => {
                        this.error = None;
                        this.player
                            .load_staged_copy(&track, staged_path, resume_pos, autoplay);
                        this.wake_poll(cx);
                        cx.notify();
                    }
                    Err(_) => {
                        this.error = Some(original_error);
                        cx.notify();
                    }
                }
            });
        }));
        true
    }

    /// Cleans up temporary staged playback copies and stops any active cast session on app quit.
    pub fn shutdown_network(&mut self) {
        if let Some(prev) = self.copy_cancel.take() {
            prev.store(true, Ordering::Relaxed);
        }
        self.copies.dispose();
        if self.cast_airplay {
            self.clear_airplay_wav();
            airplay::stop();
            self.cast_airplay = false;
        }
        if let Ok(mut guard) = self.cast_session.lock() {
            guard.stop();
        }
    }
}

fn resolve_source_path(path: &str) -> String {
    if smb::is_smb_url(path) {
        smb::resolve_mounted_path(path)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string())
    } else {
        path.to_string()
    }
}

fn needs_airplay_wav(path: &str) -> bool {
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    matches!(ext.as_deref(), Some("ogg" | "oga" | "opus" | "webm"))
}
