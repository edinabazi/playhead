//! ListenBrainz account state is device-local. The OS credential store holds the
//! token, and only completed listens are eligible for persistent retries.

use std::{collections::VecDeque, fs, path::Path, sync::Arc, time::Duration};

use gpui_kit::{Context, Entity, Task};
use playhead_core::{
    artwork::write_atomically_no_sync,
    lastfm,
    listenbrainz::{Client, Error, Listen},
};
use playhead_model::{actions::Tone, ids};
use serde::{Deserialize, Serialize};

use super::{IntegrationsEvent, IntegrationsStore, PlaybackStore, ScrobbleTracker};

#[derive(Serialize, Deserialize)]
pub struct Account {
    pub username: String,
    pub server: String,
    pub scrobble: bool,
    pub now_playing: bool,
    pub queue: VecDeque<Listen>,
}

impl Account {
    fn save(&self, path: &Path) -> std::io::Result<()> {
        write_atomically_no_sync(path, &serde_json::to_vec(self)?)
    }
}

#[derive(Default)]
pub struct Session {
    pub account: Option<Account>,
    pub busy: bool,
    pub error: Option<&'static str>,
    client: Option<Arc<Client>>,
    tracker: Option<ScrobbleTracker>,
    sending: Option<Task<()>>,
    broadcasting: Option<Task<()>>,
    backoff: u64,
}

impl Session {
    pub fn needs_token(&self) -> bool {
        self.account.is_some() && self.client.is_none() && !self.busy
    }

    fn stop(&mut self) {
        self.client = None;
        self.sending = None;
        self.broadcasting = None;
    }

    fn next_listen(&self) -> Option<&Listen> {
        self.account.as_ref().filter(|a| a.scrobble)?.queue.front()
    }

    /// Keep the head of the queue through outages and reauthentication.
    /// Only a successful submission or an invalid payload consumes it.
    fn finish_listen(&mut self, result: Result<(), Error>) {
        self.sending = None;
        match result {
            Ok(()) | Err(Error::Rejected) => {
                self.backoff = 0;
                if let Some(account) = &mut self.account {
                    account.queue.pop_front();
                }
            }
            Err(Error::Retry) => self.backoff = (self.backoff * 2).clamp(15, 300),
            Err(Error::Token) => self.expired(),
            Err(Error::Server) => {
                self.stop();
                self.error = Some("Check your API server and reconnect.");
            }
        }
    }

    fn expired(&mut self) {
        self.stop();
        self.error = Some("Token rejected. Reconnect to resume.");
    }
}

impl IntegrationsStore {
    pub fn listenbrainz(&self) -> &Session {
        &self.listenbrainz
    }

    // Scope keychain entries to both the profile and the exact API destination.
    pub fn listenbrainz_key(&self, server: &str) -> String {
        format!(
            "playhead://listenbrainz/{}/{}",
            ids::make_id(&self.paths.root.to_string_lossy()),
            ids::make_id(server)
        )
    }

    pub(super) fn restore_listenbrainz(&mut self, cx: &mut Context<Self>) {
        let path = self.paths.listenbrainz_state();
        let Ok(bytes) = fs::read(path) else { return };
        let Ok(account) = serde_json::from_slice::<Account>(&bytes) else {
            self.listenbrainz.error = Some("Couldn’t read saved account.");
            return;
        };
        let read = cx.read_credentials(&self.listenbrainz_key(&account.server));
        self.listenbrainz.account = Some(account);
        self.listenbrainz.busy = true;
        cx.spawn(async move |this, cx| {
            let result = read.await;
            let _ = this.update(cx, |this, cx| {
                let lb = &mut this.listenbrainz;
                lb.busy = false;
                let Some(account) = lb.account.as_ref() else {
                    return;
                };
                lb.client = result
                    .ok()
                    .flatten()
                    .filter(|(user, _)| user == &account.username)
                    .and_then(|(_, bytes)| String::from_utf8(bytes).ok())
                    .and_then(|token| Client::new(&account.server, &token).ok())
                    .map(Arc::new);
                if lb.client.is_none() {
                    lb.error = Some("Couldn’t read token. Reconnect to resume.");
                } else {
                    this.flush_listenbrainz(cx);
                    this.on_playback_changed(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn connect_listenbrainz(
        &mut self,
        client: Client,
        username: String,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let lb = &mut self.listenbrainz;
        if lb.account.is_none() {
            let account = Account {
                username,
                server: client.server().into(),
                scrobble: true,
                now_playing: true,
                queue: VecDeque::new(),
            };
            account
                .save(&self.paths.listenbrainz_state())
                .map_err(|_| "Couldn’t save the account.")?;
            lb.account = Some(account);
        }
        if let Some(track) = &mut lb.tracker {
            track.resume_scrobbling();
        }
        lb.client = Some(Arc::new(client));
        lb.error = None;
        lb.backoff = 0;
        self.flush_listenbrainz(cx);
        self.on_playback_changed(cx);
        cx.notify();
        Ok(())
    }

    pub fn disconnect_listenbrainz(&mut self, cx: &mut Context<Self>) {
        let Some(account) = &self.listenbrainz.account else {
            return;
        };
        let key = self.listenbrainz_key(&account.server);
        self.listenbrainz.stop();
        self.listenbrainz.busy = true;
        cx.notify();
        let delete = cx.delete_credentials(&key);
        cx.spawn(async move |this, cx| {
            // Some keychains report a missing entry as a deletion error.
            let removed = delete.await.is_ok()
                || matches!(cx.update(|cx| cx.read_credentials(&key)).await, Ok(None));
            let _ = this.update(cx, |this, cx| {
                this.listenbrainz.busy = false;
                if !removed {
                    this.listenbrainz.error =
                        Some("Couldn’t remove saved token. Try disconnecting again.");
                } else if fs::remove_file(this.paths.listenbrainz_state())
                    .is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)
                {
                    this.listenbrainz.error = Some("Couldn’t remove saved account.");
                } else {
                    this.listenbrainz = Session::default();
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_listenbrainz_sharing(
        &mut self,
        scrobble: bool,
        now_playing: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(account) = self.listenbrainz.account.as_mut() else {
            return;
        };
        if !account.scrobble && scrobble {
            if let Some(track) = &mut self.listenbrainz.tracker {
                track.resume_scrobbling();
            }
        }
        account.scrobble = scrobble;
        account.now_playing = now_playing;
        if !now_playing {
            self.listenbrainz.broadcasting = None;
        }
        self.save_listenbrainz(cx);
        self.flush_listenbrainz(cx);
        self.on_playback_changed(cx);
    }

    fn save_listenbrainz(&mut self, cx: &mut Context<Self>) {
        if let Some(account) = &self.listenbrainz.account {
            if account.save(&self.paths.listenbrainz_state()).is_err() {
                self.listenbrainz.error = Some("Couldn’t save ListenBrainz changes to disk.");
            }
        }
        cx.notify();
    }

    pub(super) fn track_listenbrainz(
        &mut self,
        playback: &Entity<PlaybackStore>,
        cx: &mut Context<Self>,
    ) {
        let lb = &mut self.listenbrainz;
        let (Some(account), Some(client)) = (&mut lb.account, &lb.client) else {
            return;
        };
        let Some(track) = ScrobbleTracker::update(&mut lb.tracker, playback.read(cx)) else {
            return;
        };
        if account.now_playing && track.now_playing_due() {
            let listen = Listen::new(&track.payload, track.duration, None);
            let client = client.clone();
            let send = cx
                .background_executor()
                .spawn(async move { client.submit(&listen) });
            lb.broadcasting = Some(cx.spawn(async move |this, cx| {
                if send.await == Err(Error::Token) {
                    let _ = this.update(cx, |this, cx| {
                        this.listenbrainz.expired();
                        cx.notify();
                    });
                }
            }));
        }
        if account.scrobble && track.listen_due(lastfm::listen_threshold_secs(track.duration)) {
            // Persist before sending so quitting during an outage doesn't lose the listen.
            account.queue.push_back(Listen::new(
                &track.payload,
                track.duration,
                Some(track.started_at_unix),
            ));
            self.save_listenbrainz(cx);
            self.flush_listenbrainz(cx);
        }
    }

    // Only one in-flight listen or retry timer. A later track can't bypass backoff.
    fn flush_listenbrainz(&mut self, cx: &mut Context<Self>) {
        let lb = &mut self.listenbrainz;
        if lb.sending.is_some() {
            return;
        }
        let (Some(listen), Some(client)) = (lb.next_listen().cloned(), &lb.client) else {
            return;
        };
        let client = client.clone();
        let delay = lb.backoff;
        lb.sending = Some(cx.spawn(async move |this, cx| {
            if delay > 0 {
                cx.background_executor()
                    .timer(Duration::from_secs(delay))
                    .await;
            }
            let enabled = this.update(cx, |this, _| {
                if this.listenbrainz.next_listen().is_some() {
                    return true;
                }
                this.listenbrainz.sending = None;
                false
            });
            if enabled.ok() != Some(true) {
                return;
            }
            let result = cx
                .background_executor()
                .spawn(async move { client.submit(&listen) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.listenbrainz.finish_listen(result);
                if result == Err(Error::Rejected) {
                    cx.emit(IntegrationsEvent::Toast {
                        text: "ListenBrainz rejected a listen.".into(),
                        tone: Tone::Error,
                    });
                }
                if matches!(result, Ok(()) | Err(Error::Rejected)) {
                    this.save_listenbrainz(cx);
                } else {
                    cx.notify();
                }
                this.flush_listenbrainz(cx);
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use playhead_core::lastfm::LastFmTrackPayload;

    #[test]
    fn pending_listens_survive_restart_backoff_and_token_expiry_in_order() {
        let track = LastFmTrackPayload::new("Example", "Song", None, None, 60.0).unwrap();
        let account = Account {
            server: "https://example.org".into(),
            username: "listener".into(),
            scrobble: true,
            now_playing: false,
            queue: [100, 200]
                .map(|ts| Listen::new(&track, 60.0, Some(ts)))
                .into(),
        };
        let saved = serde_json::to_vec(&account).unwrap();
        let mut session = Session {
            account: Some(serde_json::from_slice(&saved).unwrap()),
            ..Default::default()
        };
        let timestamp = |session: &Session| {
            serde_json::to_value(session.next_listen()).unwrap()["listened_at"].as_u64()
        };
        for seconds in [15, 30, 60, 120, 240, 300, 300] {
            session.finish_listen(Err(Error::Retry));
            assert_eq!(session.backoff, seconds);
            assert_eq!(timestamp(&session), Some(100));
        }
        session.account.as_mut().unwrap().scrobble = false;
        assert!(session.next_listen().is_none());
        session.account.as_mut().unwrap().scrobble = true;
        session.finish_listen(Err(Error::Token));
        assert!(session.needs_token());
        assert_eq!(timestamp(&session), Some(100));
        session.finish_listen(Ok(()));
        assert_eq!(session.backoff, 0);
        assert_eq!(timestamp(&session), Some(200));
        session.finish_listen(Err(Error::Rejected));
        assert!(session.next_listen().is_none());
    }
}
