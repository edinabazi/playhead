//! What the playback store does on each poll: engine events, loops, the limiter badge, the
//! sleep timer and saving the position, and moving on when a track ends.

use std::time::Instant;

use gpui_kit::Context;
use playhead_model::navigation;
use playhead_model::player::PlayerEvent;
use playhead_model::sleep::SleepTimer;

use super::{PlaybackEvent, PlaybackStore, LIMITER_ACTIVE_DB, POSITION_SAVE};

impl PlaybackStore {
    pub(super) fn tick(&mut self, cx: &mut Context<Self>) {
        let before = self.player.status().clone();
        for event in self.player.poll() {
            match event {
                PlayerEvent::Ended { track_id } => self.on_end(&track_id, cx),
                PlayerEvent::Failed { message, .. } => self.error = Some(message),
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
        if *self.player.status() != before {
            cx.notify();
        }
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
