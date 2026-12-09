//! What the playback store does on each poll: engine events, loops, the limiter badge, the
//! sleep timer and saving the position, and moving on when a track ends.

use std::time::{Duration, Instant};

use gpui_kit::Context;
use playhead_model::navigation;
use playhead_model::player::{PlayerEvent, PlayerStatus};
use playhead_model::sleep::SleepTimer;

use crate::platform::airplay;

use super::{
    PlaybackEvent, PlaybackStore, LIMITER_ACTIVE_DB, POLL_ACTIVE, POLL_IDLE, POSITION_SAVE,
};

/// Minimum interval between steady-playback UI redraws (~15 Hz ceiling for very short tracks).
const POSITION_NOTIFY_MIN: Duration = Duration::from_millis(66);
/// Maximum interval between steady-playback UI redraws (5 Hz floor for synced lyrics/progress).
const POSITION_NOTIFY_MAX: Duration = Duration::from_millis(200);
/// Reference waveform width in logical pixels for deciding when the playhead visibly moved.
const WAVEFORM_NOTIFY_PX: f64 = 900.0;

/// Whether a polled `PlayerStatus` change needs to wake UI observers.
///
/// Engine ticks run at 30 Hz (`POLL_ACTIVE`) for snappy transitions, loops, and open level meters,
/// but `peak_left`/`peak_right`/`limiter_reduction_db` are read directly by `LevelsMeter` (and
/// `limiter_active()` notifies on its own). Notifying the whole window on every 33 ms tick even
/// when the waveform cursor moved less than a pixel caused constant ~40% CPU usage (#80).
fn should_notify_status(
    before: &PlayerStatus,
    now: &PlayerStatus,
    last_notified_pos: f64,
    elapsed_since_notify: Duration,
) -> bool {
    let discrete_changed = before.track_id != now.track_id
        || before.playing != now.playing
        || before.loading != now.loading
        || before.buffering != now.buffering
        || (before.duration - now.duration).abs() > 1e-6;
    if discrete_changed {
        return true;
    }
    if (now.position - before.position).abs() <= f64::EPSILON {
        return false;
    }
    // Immediate redraw on seeks, loop wraps, or resets.
    let jumped = now.position < before.position || (now.position - before.position).abs() > 0.25;
    if jumped {
        return true;
    }
    // Always redraw when the displayed whole second rolls over.
    if now.position.floor() != last_notified_pos.floor() {
        return true;
    }
    if elapsed_since_notify < POSITION_NOTIFY_MIN {
        return false;
    }
    if elapsed_since_notify >= POSITION_NOTIFY_MAX {
        return true;
    }
    // Redraw once the playhead has moved ~1 logical pixel across a wide waveform.
    now.duration > 0.0 && (now.position - last_notified_pos).abs() >= now.duration / WAVEFORM_NOTIFY_PX
}

impl PlaybackStore {
    /// Polls the audio engine and returns the next poll delay, or `None` to go completely idle.
    pub(super) fn tick(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        if self.cast_airplay {
            return self.tick_airplay(cx);
        }
        let before = self.player.status().clone();
        for event in self.player.poll() {
            match event {
                PlayerEvent::Ended { track_id } => self.on_end(&track_id, cx),
                PlayerEvent::Transitioned { track_id, .. } => self.on_transitioned(&track_id, cx),
                PlayerEvent::Failed { track_id, message } => {
                    if !self.try_staged_copy_recovery(&track_id, message.clone(), cx) {
                        self.error = Some(message);
                    }
                }
                PlayerEvent::OutputFailed(message) => {
                    self.error = Some(format!("No audio output: {message}"))
                }
                PlayerEvent::OutputDisconnected(device) => {
                    self.library.update(cx, |library, cx| {
                        library.toast(
                            format!("Paused — {device} disconnected"),
                            playhead_model::actions::Tone::Info,
                            cx,
                        );
                    });
                }
                PlayerEvent::Loaded { .. } => {}
            }
        }
        self.follow_device_profile(cx);
        if let Some(start) = self
            .section
            .and_then(|section| section.wrap(self.player.status().position))
        {
            self.player.seek(start);
        } else if self.section.is_none()
            && self.player.status().playing
            && !self.player.status().loading
            && self
                .active_marker_range(cx)
                .reached_end(self.player.status().position, self.marker_end_armed)
        {
            if let Some(track_id) = self.track.as_ref().map(|t| t.id.clone()) {
                self.marker_end_armed = false;
                self.on_end(&track_id, cx);
            }
        }
        let limiter_was = self.limiter_active();
        if self.player.status().limiter_reduction_db <= LIMITER_ACTIVE_DB {
            self.limiter_at = Some(Instant::now());
        }
        if self.limiter_active() != limiter_was {
            cx.notify();
        }
        if self.sleep.is_some_and(|timer| timer.is_due(Instant::now())) {
            self.stop_for_sleep(cx);
        }
        if self.player.status().playing && self.last_position_save.elapsed() >= POSITION_SAVE {
            self.remember_position(cx);
        }
        self.record_play_once_heard(cx);
        let status = self.player.status();
        if should_notify_status(
            &before,
            status,
            self.last_notified_position,
            self.last_notified_at.elapsed(),
        ) {
            self.last_notified_position = status.position;
            self.last_notified_at = Instant::now();
            cx.notify();
        }
        if status.playing || status.loading || status.buffering || self.limiter_active() {
            self.idle_quiet_ticks = 0;
            return Some(POLL_ACTIVE);
        }
        if self.sleep.is_some() {
            return Some(POLL_IDLE);
        }
        let has_meters =
            status.peak_left > 0.0 || status.peak_right > 0.0 || status.limiter_reduction_db < 0.0;
        if has_meters || self.idle_quiet_ticks < 2 {
            self.idle_quiet_ticks = if has_meters {
                0
            } else {
                self.idle_quiet_ticks.saturating_add(1)
            };
            return Some(POLL_IDLE);
        }
        None
    }

    fn tick_airplay(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        let before = self.cast_status.clone();
        let ap = airplay::status();
        let fallback_dur = self.track.as_ref().map_or(0.0, |t| t.duration);
        self.cast_status.position = ap.position;
        self.cast_status.duration = if ap.duration > 0.0 {
            ap.duration
        } else {
            fallback_dur
        };
        self.cast_status.playing = ap.playing;
        self.cast_status.buffering = ap.buffering;
        self.cast_playing = ap.playing || ap.buffering;

        if let Some(err) = ap.error {
            if self.error.is_none() {
                self.error = Some(format!("Casting failed: {err}"));
                self.cast_playing = false;
                cx.notify();
            }
        }
        if ap.ended {
            if let Some(track_id) = self.track.as_ref().map(|t| t.id.clone()) {
                self.on_end(&track_id, cx);
            }
        } else if let Some(start) = self
            .section
            .and_then(|section| section.wrap(self.cast_status.position))
        {
            airplay::seek(start);
            self.cast_status.position = start;
        } else if self.section.is_none()
            && self.cast_status.playing
            && self
                .active_marker_range(cx)
                .reached_end(self.cast_status.position, self.marker_end_armed)
        {
            if let Some(track_id) = self.track.as_ref().map(|t| t.id.clone()) {
                self.marker_end_armed = false;
                self.on_end(&track_id, cx);
            }
        }
        if self.sleep.is_some_and(|timer| timer.is_due(Instant::now())) {
            self.stop_for_sleep(cx);
        }
        if self.cast_status.playing && self.last_position_save.elapsed() >= POSITION_SAVE {
            self.remember_position(cx);
        }
        if should_notify_status(
            &before,
            &self.cast_status,
            self.last_notified_position,
            self.last_notified_at.elapsed(),
        ) {
            self.last_notified_position = self.cast_status.position;
            self.last_notified_at = Instant::now();
            cx.notify();
        }
        if self.cast_status.playing || self.cast_status.buffering {
            Some(POLL_ACTIVE)
        } else {
            // Keep light polling while AirPlay is active so remote Play/Pause stays in sync.
            Some(POLL_IDLE)
        }
    }

    fn stop_for_sleep(&mut self, cx: &mut Context<Self>) {
        self.sleep = None;
        if self.cast_airplay {
            airplay::pause();
            self.cast_playing = false;
            self.cast_status.playing = false;
        } else if self.cast_device.is_some() {
            if self.cast_playing {
                self.cast_toggle(cx);
            }
        } else {
            self.player.pause();
        }
        self.remember_position(cx);
        cx.emit(PlaybackEvent::SleepStopped);
        cx.notify();
    }

    fn on_transitioned(&mut self, track_id: &str, cx: &mut Context<Self>) {
        if let Some(prev) = self.track.as_ref().map(|t| t.id.clone()) {
            self.clear_position(&prev, cx);
        }
        let Some(track) = self.lookup_track(track_id, cx) else {
            return;
        };
        let id = track.id.clone();
        self.error = None;
        self.section = None;
        self.copy_attempted = false;
        self.library.update(cx, |library, cx| {
            library.update_session(cx, |shell| {
                shell.settings.session.active_track_id = Some(id.clone());
                playhead_model::queue::set_active_track(&mut shell.settings.session.queue, &id);
            })
        });
        self.load_waveform(&track, cx);
        let range = self.marker_range_for(&track, cx);
        self.marker_end_seen = range.end;
        self.marker_end_armed = range.should_arm_end(0.0);
        self.set_track(Some(track));
        self.sync_gapless_next(cx);
        cx.emit(PlaybackEvent::TrackChanged(id));
        cx.notify();
    }

    fn on_end(&mut self, track_id: &str, cx: &mut Context<Self>) {
        // A loop that runs to the end of the track restarts instead of moving on.
        if let Some(section) = self.section {
            if self.is_casting() {
                self.cast_seek(section.start, cx);
                if !self.cast_playing {
                    self.cast_toggle(cx);
                }
            } else {
                self.player.seek(section.start);
                self.player.play();
            }
            return;
        }
        self.clear_position(track_id, cx);
        if self.sleep == Some(SleepTimer::EndOfTrack) {
            self.stop_for_sleep(cx);
            return;
        }
        let session = &self.shell(cx).settings.session;
        let next = navigation::on_end(
            &session.queue,
            session.shuffle_enabled,
            session.repeat_mode,
            &[],
            track_id,
        );
        if matches!(next, navigation::NextTrack::Stop) {
            let station_on = self.shell(cx).settings.soundcloud.station_enabled;
            let sc_connected = self.integrations.read(cx).soundcloud().connected;
            if station_on && sc_connected {
                if let Some(seed) = self.track.clone().filter(|t| t.is_soundcloud()) {
                    self.integrations.update(cx, |int, cx| {
                        int.start_soundcloud_station(seed, true, cx);
                    });
                    return;
                }
            }
        }
        self.follow(next, true, cx);
    }
}

impl PlaybackStore {
    /// Adds the playing track to Recently Played once it has been heard long enough to count
    /// (`history::counts_as_play`), once per time it is loaded.
    fn record_play_once_heard(&mut self, cx: &mut Context<Self>) {
        let Some(track) = self
            .track
            .as_ref()
            .filter(|track| !track.is_remote() && !self.external_tracks.contains_key(&track.id))
        else {
            return;
        };
        let history = self.library.read(cx).shell().settings.history.clone();
        if !history.enabled {
            return;
        }
        let status = self.player.status();
        if !status.playing {
            return;
        }
        match &self.play_recorded {
            Some((id, _)) if *id == track.id => {}
            _ => self.play_recorded = Some((track.id.clone(), false)),
        }
        let duration = if status.duration > 0.0 { status.duration } else { track.duration };
        let heard =
            playhead_model::history::counts_as_play(status.position, duration, history.counts);
        if let Some((id, recorded @ false)) = self.play_recorded.as_mut() {
            if heard {
                *recorded = true;
                let id = id.clone();
                self.library.update(cx, |library, cx| library.record_play(&id, cx));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing_status(position: f64, duration: f64) -> PlayerStatus {
        PlayerStatus {
            track_id: Some("t1".into()),
            playing: true,
            position,
            duration,
            ..PlayerStatus::default()
        }
    }

    #[test]
    fn peak_meter_changes_alone_do_not_trigger_window_redraw() {
        let before = playing_status(10.1, 210.0);
        let mut after = before.clone();
        after.peak_left = 0.8;
        after.peak_right = 0.6;
        assert!(!should_notify_status(
            &before,
            &after,
            10.1,
            Duration::from_millis(33)
        ));
    }

    #[test]
    fn discrete_changes_seeks_and_second_rollovers_notify_immediately() {
        let before = playing_status(10.2, 210.0);
        let paused = PlayerStatus { playing: false, ..before.clone() };
        assert!(should_notify_status(&before, &paused, 10.2, Duration::ZERO));

        let seeked = playing_status(42.0, 210.0);
        assert!(should_notify_status(&before, &seeked, 10.2, Duration::ZERO));

        let next_second = playing_status(11.01, 210.0);
        assert!(should_notify_status(
            &before,
            &next_second,
            10.95,
            Duration::from_millis(33)
        ));
    }

    #[test]
    fn steady_playback_paces_redraws_by_pixel_movement() {
        // On a 210 s track, 33 ms moves < 0.15 px and must not redraw.
        let before = playing_status(10.10, 210.0);
        let tiny = playing_status(10.133, 210.0);
        assert!(!should_notify_status(
            &before,
            &tiny,
            10.10,
            Duration::from_millis(33)
        ));
        // After 200 ms (5 Hz floor), redraws resume for smooth progress & synced lyrics.
        let after_200ms = playing_status(10.30, 210.0);
        assert!(should_notify_status(
            &before,
            &after_200ms,
            10.10,
            Duration::from_millis(200)
        ));
        // On a short 20 s track, 70 ms moves > 3 px, so it notifies smoothly up to ~15 Hz.
        let short_before = playing_status(5.10, 20.0);
        let short_after = playing_status(5.17, 20.0);
        assert!(should_notify_status(
            &short_before,
            &short_after,
            5.10,
            Duration::from_millis(70)
        ));
    }
}
