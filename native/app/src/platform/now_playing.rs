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
        // While playing, the system advances the time itself; send it again only after a
        // jump (a seek), a pause or a new track.
        let expected = match (self.shown.playing, self.shown.sent_at) {
            (true, Some(at)) => self.shown.position + at.elapsed().as_secs_f64(),
            _ => self.shown.position,
        };
        let jumped = (position - expected).abs() > 1.5;
        if !changed_track && playing == self.shown.playing && !jumped {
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
