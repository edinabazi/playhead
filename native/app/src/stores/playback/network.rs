//! Network playback helpers for `PlaybackStore`:
//! 1. Temporary local staging copies (`PlaybackCopies`) when direct playback from a mounted
//!    SMB/NFS/external drive fails.
//! 2. DLNA/UPnP and AirPlay casting discovery and remote playback control.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::Context;
use playhead_core::cast::{self, CastDevice, CastTrackMeta};
use playhead_model::actions::Tone;
use playhead_model::network::smb;
use playhead_model::records::LibraryTrack;

use super::PlaybackStore;

const DISCOVER_TIMEOUT: Duration = Duration::from_secs(2);

impl PlaybackStore {
    pub fn cast_devices(&self) -> &[CastDevice] {
        &self.cast_devices
    }

    pub fn active_cast_device(&self) -> Option<&CastDevice> {
        self.cast_device.as_ref()
    }

    pub fn is_discovering_cast(&self) -> bool {
        self.cast_discovering
    }

    /// Scans the LAN for DLNA/UPnP and AirPlay speakers on a background thread.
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

    /// Switches audio output between local speakers (`None`) and a network speaker (`Some`).
    pub fn select_cast_device(&mut self, device: Option<CastDevice>, cx: &mut Context<Self>) {
        if self.cast_device == device {
            return;
        }
        let session = self.cast_session.clone();
        let selected = device.clone();
        let position = self.player.status().position;
        let was_playing = self.player.status().playing || self.cast_playing;
        let current_track = self.track.clone();
        self.cast_device = device;
        self.cast_playing = false;

        if selected.is_some() {
            // Pause local output when switching to a network receiver.
            self.player.pause();
        }
        cx.background_executor()
            .spawn({
                let session = session.clone();
                let selected = selected.clone();
                async move {
                    if let Ok(mut guard) = session.lock() {
                        guard.select(selected);
                    }
                }
            })
            .detach();

        if let Some(track) = current_track {
            if let Some(ref target) = self.cast_device {
                let name = target.name().to_string();
                self.library.update(cx, |lib, cx| {
                    lib.toast(format!("Casting to {name}"), Tone::Info, cx)
                });
                self.cast_current_track(&track, position, cx);
            } else {
                // Returning to local playback resumes from the current position.
                let headers = self.library.read(cx).auth_headers_for_url(&track.path);
                self.player
                    .load_with_headers(&track, headers, position, was_playing);
                self.wake_poll(cx);
            }
        }
        cx.notify();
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
        let source = if smb::is_smb_url(&track.path) {
            smb::resolve_mounted_path(&track.path)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| track.path.clone())
        } else {
            track.path.clone()
        };
        let meta = CastTrackMeta {
            title: track.display_title().to_string(),
            artist: track.display_artist().to_string(),
            album: track.album.clone().unwrap_or_default(),
            duration: track.duration,
        };
        self.cast_playing = true;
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
                    this.error = Some(format!("Casting failed: {error}"));
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn cast_toggle(&mut self, cx: &mut Context<Self>) {
        let next_playing = !self.cast_playing;
        self.cast_playing = next_playing;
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

    pub(super) fn cast_seek(&self, seconds: f64, cx: &mut Context<Self>) {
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
        if let Ok(mut guard) = self.cast_session.lock() {
            guard.stop();
        }
    }
}
