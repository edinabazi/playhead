//! Keeps Discord Rich Presence in sync with `PlaybackStore` and the "Show in Discord" setting.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use gpui_kit::{AppContext, Context, Entity, Subscription};
use playhead_core::discord::{DiscordActivity, DiscordClient};

use crate::stores::{LibraryStore, PlaybackStore};

pub struct DiscordPresence {
    client: Arc<Mutex<DiscordClient>>,
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    last_enabled: bool,
    last_track_id: Option<String>,
    last_playing: bool,
    last_position: f64,
    last_sent_at: Option<Instant>,
    _subscriptions: Vec<Subscription>,
}

impl DiscordPresence {
    pub fn start(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        cx: &mut gpui_kit::App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let subscriptions = vec![
                cx.observe(&library, |this: &mut Self, _, cx| this.sync(cx)),
                cx.observe(&playback, |this: &mut Self, _, cx| this.sync(cx)),
            ];
            let mut this = Self {
                client: Arc::new(Mutex::new(DiscordClient::default())),
                library,
                playback,
                last_enabled: false,
                last_track_id: None,
                last_playing: false,
                last_position: 0.0,
                last_sent_at: None,
                _subscriptions: subscriptions,
            };
            this.sync(cx);
            this
        })
    }

    pub fn disconnect(&self, cx: &gpui_kit::App) {
        let client = self.client.clone();
        cx.background_executor()
            .spawn(async move {
                if let Ok(mut guard) = client.lock() {
                    guard.disconnect();
                }
            })
            .detach();
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let enabled = self.library.read(cx).shell().settings.discord.enabled;
        if !enabled {
            if self.last_enabled {
                self.last_enabled = false;
                self.last_track_id = None;
                self.last_playing = false;
                self.disconnect(cx);
            }
            return;
        }
        let playback = self.playback.read(cx);
        let status = playback.status();
        let playing = playback.is_playing();
        let track = playback.track();
        let track_id = track.map(|t| t.id.clone());
        let position = status.position;

        // Only push updates when enablement, track, play state, or a real seek (> 3 s drift) occurs.
        let expected_pos = match self.last_sent_at {
            Some(at) if self.last_playing => self.last_position + at.elapsed().as_secs_f64(),
            _ => self.last_position,
        };
        let seeked = playing && (position - expected_pos).abs() > 3.0;
        let changed = enabled != self.last_enabled
            || track_id != self.last_track_id
            || playing != self.last_playing
            || seeked;
        if !changed {
            return;
        }

        self.last_enabled = enabled;
        self.last_track_id = track_id;
        self.last_playing = playing;
        self.last_position = position;
        self.last_sent_at = Some(Instant::now());

        let activity = if playing {
            track.map(|t| DiscordActivity {
                title: t.display_title().to_string(),
                artist: t.display_artist().to_string(),
                album: t.album.clone().unwrap_or_default(),
                position_seconds: position,
                duration_seconds: status.duration.max(t.duration),
            })
        } else {
            None
        };
        let client = self.client.clone();
        cx.background_executor()
            .spawn(async move {
                if let Ok(mut guard) = client.lock() {
                    guard.update(activity.as_ref());
                }
            })
            .detach();
    }
}
