//! Media keys and the system's Now Playing controls (Electron gets these from Chromium's Media
//! Session and `media-shortcuts.ts`): Now Playing on macOS, SMTC on Windows, MPRIS on Linux.

use std::time::{Duration, Instant};

use futures::channel::mpsc::{unbounded, UnboundedReceiver};
use futures::StreamExt;
use gpui_kit::{App, AppContext, Context, Entity, Subscription, Task, Window};
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};

use crate::stores::PlaybackStore;

/// What the system was last told, so it is only told again when something changes.
#[derive(Default, PartialEq)]
struct Shown {
    track_id: Option<String>,
    playing: bool,
    /// Where the track was when last sent, and when.
    position: f64,
    sent_at: Option<Instant>,
}

/// Whether the system advances the time itself while a track plays. Now Playing and SMTC do.
/// MPRIS doesn't: a desktop asks for `Position` whenever it likes, for example when its media
/// panel opens, and gets the value sent last.
const SYSTEM_KEEPS_TIME: bool = cfg!(any(target_os = "macos", target_os = "windows"));

/// The state last sent, as it matters to the next one.
#[derive(Clone, Copy)]
struct Sent {
    playing: bool,
    position: f64,
    ago: Duration,
}

/// Whether the system needs telling about the same track again: it paused or resumed, it jumped (a
/// seek), or, where the system doesn't keep the time, it is at another whole second. The
/// playback store already wakes its observers for that second, so this adds no wake-up.
fn needs_sending(last: Option<Sent>, playing: bool, position: f64, system_keeps_time: bool) -> bool {
    // Nothing sent yet: the player is stopped at 0, as the system assumes.
    let last = last.unwrap_or(Sent {
        playing: false,
        position: 0.0,
        ago: Duration::ZERO,
    });
    if playing != last.playing {
        return true;
    }
    if !system_keeps_time {
        return position.floor() != last.position.floor();
    }
    let expected = if last.playing {
        last.position + last.ago.as_secs_f64()
    } else {
        last.position
    };
    (position - expected).abs() > 1.5
}

pub struct NowPlaying {
    playback: Entity<PlaybackStore>,
    controls: MediaControls,
    shown: Shown,
    _events: Task<()>,
    _observe: Subscription,
}

impl NowPlaying {
    /// Registers with the system. Returns `None` where it is not available (no D-Bus session,
    /// no window handle on Windows), which leaves the app working without media keys.
    pub fn start(
        playback: Entity<PlaybackStore>,
        window: &Window,
        cx: &mut App,
    ) -> Option<Entity<Self>> {
        // SMTC belongs to a window on Windows; the other systems take none.
        #[cfg(target_os = "windows")]
        let hwnd = super::win32::handle(window);
        #[cfg(not(target_os = "windows"))]
        let hwnd = {
            let _ = window;
            None
        };
        let config = PlatformConfig {
            display_name: "Playhead",
            dbus_name: "playhead",
            hwnd,
        };
        let mut controls = match MediaControls::new(config) {
            Ok(controls) => controls,
            Err(error) => {
                log::warn!("media controls are not available: {error:?}");
                return None;
            }
        };
        let (sender, receiver) = unbounded();
        if let Err(error) = controls.attach(move |event| {
            let _ = sender.unbounded_send(event);
        }) {
            log::warn!("could not attach media controls: {error:?}");
            return None;
        }
        Some(cx.new(|cx| {
            let observe = cx.observe(&playback, |this: &mut Self, _, cx| this.sync(cx));
            let events = cx.spawn(async move |this, cx| Self::listen(this, receiver, cx).await);
            Self {
                playback,
                controls,
                shown: Shown::default(),
                _events: events,
                _observe: observe,
            }
        }))
    }

    async fn listen(
        this: gpui_kit::WeakEntity<Self>,
        mut receiver: UnboundedReceiver<MediaControlEvent>,
        cx: &mut gpui_kit::AsyncApp,
    ) {
        while let Some(event) = receiver.next().await {
            if this.update(cx, |this, cx| this.handle(event, cx)).is_err() {
                break;
            }
        }
    }

    fn handle(&mut self, event: MediaControlEvent, cx: &mut Context<Self>) {
        let playing = self.playback.read(cx).is_playing_or_loading();
        let step = self.playback.read(cx).seek_step(cx).max(1.0);
        self.playback.update(cx, |playback, cx| match event {
            MediaControlEvent::Toggle => playback.toggle(cx),
            MediaControlEvent::Play if !playing => playback.toggle(cx),
            MediaControlEvent::Pause | MediaControlEvent::Stop if playing => playback.toggle(cx),
            MediaControlEvent::Next => playback.step(1, cx),
            MediaControlEvent::Previous => playback.step(-1, cx),
            MediaControlEvent::Seek(direction) => playback.seek_by(signed(direction, step), cx),
            MediaControlEvent::SeekBy(direction, by) => {
                playback.seek_by(signed(direction, by.as_secs_f64()), cx)
            }
            MediaControlEvent::SetPosition(MediaPosition(at)) => {
                playback.seek_to(at.as_secs_f64(), cx)
            }
            _ => {}
        });
        if matches!(event, MediaControlEvent::Raise) {
            crate::platform::menu::reveal_main_window(cx);
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let playback = self.playback.read(cx);
        let status = playback.status();
        let (track_id, playing, position) = (
            status.track_id.clone(),
            playback.is_playing_or_loading(),
            status.position,
        );
        let changed_track = track_id != self.shown.track_id;
        if changed_track {
            let track = playback.track();
            let cover = track
                .and_then(|track| track.artwork_file())
                .map(|path| format!("file://{path}"));
            let metadata = MediaMetadata {
                title: track.map(|track| track.display_title()),
                artist: track.map(|track| track.display_artist()),
                album: track.and_then(|track| track.album.as_deref()),
                cover_url: cover.as_deref(),
                duration: (status.duration > 0.0).then(|| Duration::from_secs_f64(status.duration)),
            };
            if let Err(error) = self.controls.set_metadata(metadata) {
                log::debug!("could not set Now Playing metadata: {error:?}");
            }
        }
        let last = self.shown.sent_at.map(|at| Sent {
            playing: self.shown.playing,
            position: self.shown.position,
            ago: at.elapsed(),
        });
        if !changed_track && !needs_sending(last, playing, position, SYSTEM_KEEPS_TIME) {
            return;
        }
        let progress = Some(MediaPosition(Duration::from_secs_f64(position.max(0.0))));
        let state = match (&track_id, playing) {
            (None, _) => MediaPlayback::Stopped,
            (Some(_), true) => MediaPlayback::Playing { progress },
            (Some(_), false) => MediaPlayback::Paused { progress },
        };
        if let Err(error) = self.controls.set_playback(state) {
            log::debug!("could not set Now Playing state: {error:?}");
        }
        self.shown = Shown {
            track_id,
            playing,
            position,
            sent_at: Some(Instant::now()),
        };
    }
}

fn signed(direction: SeekDirection, seconds: f64) -> f64 {
    match direction {
        SeekDirection::Forward => seconds,
        SeekDirection::Backward => -seconds,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(playing: bool, position: f64, seconds_ago: f64) -> Option<Sent> {
        Some(Sent {
            playing,
            position,
            ago: Duration::from_secs_f64(seconds_ago),
        })
    }

    #[test]
    fn a_system_that_keeps_time_hears_only_of_jumps_and_pauses() {
        assert!(!needs_sending(sent(true, 1.0, 30.0), true, 31.0, true));
        assert!(needs_sending(sent(true, 1.0, 30.0), true, 60.0, true));
        assert!(needs_sending(sent(true, 1.0, 30.0), false, 31.0, true));
        assert!(!needs_sending(sent(false, 31.0, 90.0), false, 31.0, true));
        assert!(needs_sending(sent(false, 31.0, 90.0), false, 45.0, true));
    }

    #[test]
    fn a_system_that_does_not_keep_time_hears_every_second() {
        assert!(needs_sending(sent(true, 1.02, 1.0), true, 2.01, false));
        // Other changes of the player within the same second send nothing.
        assert!(!needs_sending(sent(true, 1.02, 0.5), true, 1.52, false));
        assert!(needs_sending(sent(true, 40.0, 0.2), true, 12.0, false));
        assert!(needs_sending(sent(true, 1.0, 0.2), false, 1.2, false));
        // A short seek while paused counts too.
        assert!(needs_sending(sent(false, 31.0, 5.0), false, 32.0, false));
    }

    #[test]
    fn a_paused_track_sends_nothing_on_any_system() {
        for keeps_time in [true, false] {
            assert!(!needs_sending(sent(false, 31.0, 600.0), false, 31.0, keeps_time));
            assert!(!needs_sending(None, false, 0.0, keeps_time));
        }
    }
}
