//! What the playback store does on each poll: engine events, loops, the limiter badge, the
//! sleep timer and saving the position, and moving on when a track ends.

use std::time::{Duration, Instant};

use gpui_kit::Context;
use playhead_model::navigation;
use playhead_model::player::PlayerEvent;
use playhead_model::sleep::SleepTimer;

use super::{
    PlaybackEvent, PlaybackStore, LIMITER_ACTIVE_DB, POLL_ACTIVE, POLL_IDLE, POSITION_SAVE,
};

impl PlaybackStore {
    /// Polls the audio engine and returns the next poll delay, or `None` to go completely idle.
    pub(super) fn tick(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        let before = self.player.status().clone();
        for event in self.player.poll() {
            match event {
                PlayerEvent::Ended { track_id } => self.on_end(&track_id, cx),
                PlayerEvent::Failed { track_id, message } => {
                    if !self.try_staged_copy_recovery(&track_id, message.clone(), cx) {
                        self.error = Some(message);
                    }
                }
                PlayerEvent::OutputFailed(message) => {
                    self.error = Some(format!("No audio output: {message}"))
                }
                PlayerEvent::Loaded { .. } => {}
            }
        }
        if let Some(start) = self
            .section
            .and_then(|section| section.wrap(self.player.status().position))
        {
            self.player.seek(start);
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
        let status = self.player.status();
        if *status != before {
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

    fn stop_for_sleep(&mut self, cx: &mut Context<Self>) {
        self.sleep = None;
        self.player.pause();
        self.remember_position(cx);
        cx.emit(PlaybackEvent::SleepStopped);
        cx.notify();
    }

    fn on_end(&mut self, track_id: &str, cx: &mut Context<Self>) {
        // A loop that runs to the end of the track restarts instead of moving on.
        if let Some(section) = self.section {
            self.player.seek(section.start);
            self.player.play();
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
        self.follow(next, true, cx);
    }
}
