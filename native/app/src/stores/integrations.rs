//! Last.fm, ListenBrainz and SoundCloud integrations state, background auth flows, scrobbling/loving,
//! SoundCloud collections/tracks caching, artwork prefetching, and stream resolution.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use gpui_kit::{App, Context, Entity, EventEmitter, Subscription, Task};
use playhead_core::artwork;
use playhead_core::http_client::{self, HttpRequest};
use playhead_core::lastfm::{self, LastFmStatus, LastFmTrackPayload};
use playhead_core::soundcloud::{
    self, ResolvedStream, SoundCloudCollection, SoundCloudComment, SoundCloudStatus,
    SoundCloudTrackRecord, SoundCloudTranscoding,
};

mod listenbrainz;
#[path = "integrations_sc.rs"]
mod sc;
use playhead_model::actions::Tone;
use playhead_model::ids;
use playhead_model::paths::DataPaths;
use playhead_model::records::{Extra, LibraryArtwork, LibraryTrack, SoundCloudInfo};

use super::library::LibraryStore;
use super::playback::PlaybackStore;

pub enum IntegrationsEvent {
    Toast { text: String, tone: Tone },
    /// SoundCloud tracks for a collection finished loading or updated (e.g. artwork cached).
    SoundCloudTracksUpdated(String),
    /// A SoundCloud related-tracks station is ready to play.
    PlaySoundCloudStation {
        start_id: String,
        track_ids: Vec<String>,
    },
}

struct ScrobbleTracker {
    play_id: u64,
    payload: LastFmTrackPayload,
    duration: f64,
    started_at_unix: u64,
    played_secs: f64,
    last_playing: bool,
    last_tick: Instant,
    now_playing_sent: bool,
    scrobbled: bool,
}

impl ScrobbleTracker {
    // Keep a clock per connected service so connecting or disconnecting one can't
    // credit earlier playback to a new account or reset the other service.
    fn update<'a>(slot: &'a mut Option<Self>, playback: &PlaybackStore) -> Option<&'a mut Self> {
        let Some(track) = playback.track() else {
            *slot = None;
            return None;
        };
        let status = playback.status();
        let playing = playback.is_playing()
            && !status.loading
            && !status.buffering
            && (playback.is_casting() || status.track_id.as_deref() == Some(&track.id));
        let duration = status.duration.max(track.duration);
        let now = Instant::now();
        if slot
            .as_ref()
            .is_none_or(|s| s.play_id != playback.play_id())
        {
            *slot = None;
            if !playing {
                return None;
            }
            *slot = Some(Self {
                play_id: playback.play_id(),
                payload: track_to_payload(track)?,
                duration,
                started_at_unix: lastfm::unix_now(),
                played_secs: 0.0,
                last_playing: false,
                last_tick: now,
                now_playing_sent: false,
                scrobbled: false,
            });
        }
        let tracker = slot.as_mut()?;
        tracker.duration = tracker.duration.max(duration);
        tracker.tick(now, playing);
        Some(tracker)
    }

    fn tick(&mut self, now: Instant, playing: bool) {
        let elapsed = now.duration_since(self.last_tick).as_secs_f64();
        // Never credit sleep, paused time or a seek's position delta.
        if self.last_playing && elapsed <= 5.0 {
            self.played_secs += elapsed;
        }
        self.last_playing = playing;
        self.last_tick = now;
    }

    /// Don't credit time spent with sharing off, or send a previously submitted play again.
    fn resume_scrobbling(&mut self) {
        self.played_secs = 0.0;
        self.last_tick = Instant::now();
        self.started_at_unix = lastfm::unix_now();
    }

    fn now_playing_due(&mut self) -> bool {
        self.last_playing && !std::mem::replace(&mut self.now_playing_sent, true)
    }

    fn listen_due(&mut self, threshold: Option<f64>) -> bool {
        threshold.is_some_and(|secs| self.played_secs >= secs)
            && !std::mem::replace(&mut self.scrobbled, true)
    }
}

pub struct IntegrationsStore {
    paths: DataPaths,
    library: Entity<LibraryStore>,
    playback: Option<Entity<PlaybackStore>>,

    listenbrainz: listenbrainz::Session,
    lastfm: LastFmStatus,
    lastfm_busy: bool,
    _lastfm_task: Option<Task<()>>,

    soundcloud: SoundCloudStatus,
    soundcloud_busy: bool,
    _soundcloud_task: Option<Task<()>>,

    soundcloud_collections: Vec<SoundCloudCollection>,
    soundcloud_collections_loading: bool,
    soundcloud_collections_loaded: bool,
    soundcloud_collections_error: Option<String>,
    _sc_collections_task: Option<Task<()>>,

    soundcloud_tracks: HashMap<String, Vec<LibraryTrack>>,
    soundcloud_loading_collection: Option<String>,
    soundcloud_track_index: HashMap<String, LibraryTrack>,
    soundcloud_artwork_inflight: HashSet<String>,
    _sc_tracks_task: Option<Task<()>>,

    soundcloud_liked_ids: HashSet<String>,
    _sc_likes_task: Option<Task<()>>,
    soundcloud_comments: HashMap<String, Vec<SoundCloudComment>>,
    soundcloud_comments_inflight: HashSet<String>,
    soundcloud_avatar_cache: HashMap<String, std::path::PathBuf>,
    soundcloud_avatar_inflight: HashSet<String>,

    scrobble: Option<ScrobbleTracker>,
    prev_favorites: HashSet<String>,
    last_sc_enabled: bool,
    last_sc_visible: Vec<String>,
    last_sc_like_sync: bool,

    _subscriptions: Vec<Subscription>,
    _deep_link_task: Option<Task<()>>,
}

impl EventEmitter<IntegrationsEvent> for IntegrationsStore {}

impl IntegrationsStore {
    pub fn new(library: Entity<LibraryStore>, cx: &mut Context<Self>) -> Self {
        let (paths, prev_favorites, sc_enabled, sc_visible, sc_like_sync) = {
            let lib = library.read(cx);
            let shell = lib.shell();
            (
                lib.paths().clone(),
                shell.favorite_track_ids.iter().cloned().collect(),
                shell.settings.soundcloud.enabled,
                shell.settings.soundcloud.visible_collections.clone(),
                shell.settings.soundcloud.like_sync_enabled,
            )
        };
        let lastfm = lastfm::load_status(&paths.lastfm_state(), &paths.lastfm_queue());
        let soundcloud = soundcloud::load_status(&paths.soundcloud_state());

        let lib_sub = cx.observe(&library, |this, _, cx| this.on_library_changed(cx));

        let mut this = Self {
            paths,
            library,
            playback: None,
            listenbrainz: Default::default(),
            lastfm,
            lastfm_busy: false,
            _lastfm_task: None,
            soundcloud,
            soundcloud_busy: false,
            _soundcloud_task: None,
            soundcloud_collections: Vec::new(),
            soundcloud_collections_loading: false,
            soundcloud_collections_loaded: false,
            soundcloud_collections_error: None,
            _sc_collections_task: None,
            soundcloud_tracks: HashMap::new(),
            soundcloud_loading_collection: None,
            soundcloud_track_index: HashMap::new(),
            soundcloud_artwork_inflight: HashSet::new(),
            _sc_tracks_task: None,
            soundcloud_liked_ids: HashSet::new(),
            _sc_likes_task: None,
            soundcloud_comments: HashMap::new(),
            soundcloud_comments_inflight: HashSet::new(),
            soundcloud_avatar_cache: HashMap::new(),
            soundcloud_avatar_inflight: HashSet::new(),
            scrobble: None,
            prev_favorites,
            last_sc_enabled: sc_enabled,
            last_sc_visible: sc_visible,
            last_sc_like_sync: sc_like_sync,
            _subscriptions: vec![lib_sub],
            _deep_link_task: None,
        };

        this.restore_listenbrainz(cx);
        // Flush any queued Last.fm scrobbles on startup if connected.
        if this.lastfm.connected && this.lastfm.queued_actions > 0 {
            this.flush_lastfm_queue(cx);
        }
        // Populate SoundCloud sidebar collections on startup if connected & enabled.
        if this.soundcloud.connected && sc_enabled {
            this.refresh_soundcloud_collections(cx);
        }
        if this.soundcloud.connected && sc_like_sync {
            this.refresh_soundcloud_likes(cx);
        }
        this.listen_for_deep_links(cx);
        this
    }

    /// Attaches `PlaybackStore` once created so both scrobblers can track playback.
    pub fn attach_playback(&mut self, playback: Entity<PlaybackStore>, cx: &mut Context<Self>) {
        let sub = cx.observe(&playback, |this, _, cx| this.on_playback_changed(cx));
        self.playback = Some(playback);
        self._subscriptions.push(sub);
    }

    fn listen_for_deep_links(&mut self, cx: &mut Context<Self>) {
        use futures::StreamExt;
        let Some(mut rx) = crate::platform::deep_link::take_receiver() else {
            return;
        };
        self._deep_link_task = Some(cx.spawn(async move |this, cx| {
            while let Some(url) = rx.next().await {
                if url.starts_with("playhead://soundcloud/callback") {
                    let _ = this.update(cx, |this, cx| {
                        this.complete_soundcloud_auth(url, cx);
                    });
                }
            }
        }));
    }

    pub fn lastfm(&self) -> &LastFmStatus {
        &self.lastfm
    }

    pub fn lastfm_busy(&self) -> bool {
        self.lastfm_busy
    }

    pub fn soundcloud(&self) -> &SoundCloudStatus {
        &self.soundcloud
    }

    pub fn soundcloud_busy(&self) -> bool {
        self.soundcloud_busy
    }

    pub fn soundcloud_collections(&self) -> &[SoundCloudCollection] {
        &self.soundcloud_collections
    }

    pub fn soundcloud_collections_loading(&self) -> bool {
        self.soundcloud_collections_loading
    }

    pub fn soundcloud_collections_error(&self) -> Option<&str> {
        self.soundcloud_collections_error.as_deref()
    }

    pub fn soundcloud_collection_title(&self, id: &str) -> Option<&str> {
        self.soundcloud_collections
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.title.as_str())
    }

    pub fn soundcloud_tracks_for(&self, collection_id: &str) -> Option<&[LibraryTrack]> {
        self.soundcloud_tracks.get(collection_id).map(Vec::as_slice)
    }

    pub fn is_loading_soundcloud_collection(&self, collection_id: &str) -> bool {
        self.soundcloud_loading_collection.as_deref() == Some(collection_id)
    }

    /// A loaded SoundCloud list holding `track_id`: the sidebar's collections first, in their
    /// order, then any other loaded list (search results, stations).
    pub fn soundcloud_collection_holding(&self, track_id: &str) -> Option<String> {
        let holds = |cid: &str| {
            self.soundcloud_tracks
                .get(cid)
                .is_some_and(|tracks| tracks.iter().any(|t| t.id == track_id))
        };
        if let Some(c) = self.soundcloud_collections.iter().find(|c| holds(&c.id)) {
            return Some(c.id.clone());
        }
        let mut others: Vec<&String> = self.soundcloud_tracks.keys().collect();
        others.sort();
        others.into_iter().find(|cid| holds(cid)).cloned()
    }

    pub fn soundcloud_track(&self, track_id: &str) -> Option<&LibraryTrack> {
        self.soundcloud_track_index.get(track_id)
    }

    // -------------------------------------------------------------------------
    // Last.fm auth & actions
    // -------------------------------------------------------------------------

    pub fn start_lastfm_auth(&mut self, cx: &mut Context<Self>) {
        if self.lastfm_busy {
            return;
        }
        self.lastfm_busy = true;
        cx.notify();
        let state_path = self.paths.lastfm_state();
        let queue_path = self.paths.lastfm_queue();
        let task = cx
            .background_executor()
            .spawn(async move { lastfm::start_auth(&state_path, &queue_path) });
        self._lastfm_task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.lastfm_busy = false;
                match result {
                    Ok((auth_url, status)) => {
                        this.lastfm = status;
                        cx.open_url(&auth_url);
                        cx.emit(IntegrationsEvent::Toast {
                            text: "Approve Playhead in your browser, then click Finish connecting."
                                .into(),
                            tone: Tone::Info,
                        });
                    }
                    Err(error) => {
                        this.lastfm = lastfm::load_status(
                            &this.paths.lastfm_state(),
                            &this.paths.lastfm_queue(),
                        );
                        cx.emit(IntegrationsEvent::Toast {
                            text: format!("Could not start Last.fm sign-in: {error}"),
                            tone: Tone::Error,
                        });
                    }
                }
                cx.notify();
            });
        }));
    }

    pub fn complete_lastfm_auth(&mut self, cx: &mut Context<Self>) {
        if self.lastfm_busy {
            return;
        }
        self.lastfm_busy = true;
        cx.notify();
        let state_path = self.paths.lastfm_state();
        let queue_path = self.paths.lastfm_queue();
        let task = cx
            .background_executor()
            .spawn(async move { lastfm::complete_auth(&state_path, &queue_path) });
        self._lastfm_task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.lastfm_busy = false;
                match result {
                    Ok(status) => {
                        let user = status.username.clone().unwrap_or_default();
                        let queued = status.queued_actions;
                        this.lastfm = status;
                        crate::telemetry::track(
                            &this.library,
                            "integration_connected",
                            crate::telemetry::props([("provider", serde_json::Value::from("lastfm"))]),
                            cx,
                        );
                        cx.emit(IntegrationsEvent::Toast {
                            text: if user.is_empty() {
                                "Connected to Last.fm.".into()
                            } else {
                                format!("Connected to Last.fm as {user}.")
                            },
                            tone: Tone::Success,
                        });
                        if queued > 0 {
                            this.flush_lastfm_queue(cx);
                        }
                    }
                    Err(error) => {
                        this.lastfm = lastfm::load_status(
                            &this.paths.lastfm_state(),
                            &this.paths.lastfm_queue(),
                        );
                        cx.emit(IntegrationsEvent::Toast {
                            text: format!("Could not finish Last.fm sign-in: {error}"),
                            tone: Tone::Error,
                        });
                    }
                }
                cx.notify();
            });
        }));
    }

    pub fn cancel_lastfm_auth(&mut self, cx: &mut Context<Self>) {
        self.lastfm = lastfm::cancel_auth(&self.paths.lastfm_state(), &self.paths.lastfm_queue());
        self.lastfm_busy = false;
        cx.notify();
    }

    pub fn disconnect_lastfm(&mut self, cx: &mut Context<Self>) {
        self.lastfm = lastfm::disconnect(&self.paths.lastfm_state(), &self.paths.lastfm_queue());
        self.lastfm_busy = false;
        self.scrobble = None;
        crate::telemetry::track(
            &self.library,
            "integration_disconnected",
            crate::telemetry::props([("provider", serde_json::Value::from("lastfm"))]),
            cx,
        );
        cx.emit(IntegrationsEvent::Toast {
            text: "Disconnected Last.fm.".into(),
            tone: Tone::Info,
        });
        cx.notify();
    }

    fn flush_lastfm_queue(&mut self, cx: &mut Context<Self>) {
        let state_path = self.paths.lastfm_state();
        let queue_path = self.paths.lastfm_queue();
        let task = cx
            .background_executor()
            .spawn(async move { lastfm::flush_queue(&state_path, &queue_path) });
        cx.spawn(async move |this, cx| {
            if let Ok(remaining) = task.await {
                let _ = this.update(cx, |this, cx| {
                    this.lastfm.queued_actions = remaining;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    // -------------------------------------------------------------------------
    // SoundCloud auth & API
    // -------------------------------------------------------------------------

    pub fn start_soundcloud_auth(&mut self, cx: &mut Context<Self>) {
        if self.soundcloud_busy {
            return;
        }
        self.soundcloud_busy = true;
        cx.notify();
        let state_path = self.paths.soundcloud_state();
        let task = cx
            .background_executor()
            .spawn(async move { soundcloud::start_auth(&state_path) });
        self._soundcloud_task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.soundcloud_busy = false;
                match result {
                    Ok((auth_url, status)) => {
                        this.soundcloud = status;
                        cx.open_url(&auth_url);
                        cx.emit(IntegrationsEvent::Toast {
                            text: "Sign in to SoundCloud in your browser. If the redirect doesn't open Playhead automatically, paste the callback URL in Settings."
                                .into(),
                            tone: Tone::Info,
                        });
                    }
                    Err(error) => {
                        this.soundcloud = soundcloud::load_status(&this.paths.soundcloud_state());
                        cx.emit(IntegrationsEvent::Toast {
                            text: format!("Could not start SoundCloud sign-in: {error}"),
                            tone: Tone::Error,
                        });
                    }
                }
                cx.notify();
            });
        }));
    }

    pub fn complete_soundcloud_auth(&mut self, callback_or_code: String, cx: &mut Context<Self>) {
        if self.soundcloud_busy {
            return;
        }
        self.soundcloud_busy = true;
        cx.notify();
        let state_path = self.paths.soundcloud_state();
        let task = cx
            .background_executor()
            .spawn(async move { soundcloud::complete_auth(&state_path, &callback_or_code) });
        self._soundcloud_task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.soundcloud_busy = false;
                match result {
                    Ok(status) => {
                        let user = status.username.clone().unwrap_or_default();
                        this.soundcloud = status;
                        crate::telemetry::track(
                            &this.library,
                            "integration_connected",
                            crate::telemetry::props([(
                                "provider",
                                serde_json::Value::from("soundcloud"),
                            )]),
                            cx,
                        );
                        this.soundcloud_collections.clear();
                        this.soundcloud_collections_loaded = false;
                        this.soundcloud_tracks.clear();
                        cx.emit(IntegrationsEvent::Toast {
                            text: if user.is_empty() {
                                "Connected to SoundCloud.".into()
                            } else {
                                format!("Connected to SoundCloud as {user}.")
                            },
                            tone: Tone::Success,
                        });
                        if this.library.read(cx).shell().settings.soundcloud.enabled {
                            this.refresh_soundcloud_collections(cx);
                        }
                        if this
                            .library
                            .read(cx)
                            .shell()
                            .settings
                            .soundcloud
                            .like_sync_enabled
                        {
                            this.refresh_soundcloud_likes(cx);
                        }
                    }
                    Err(error) => {
                        this.soundcloud = soundcloud::load_status(&this.paths.soundcloud_state());
                        cx.emit(IntegrationsEvent::Toast {
                            text: format!("SoundCloud sign-in failed: {error}"),
                            tone: Tone::Error,
                        });
                    }
                }
                cx.notify();
            });
        }));
    }

    pub fn cancel_soundcloud_auth(&mut self, cx: &mut Context<Self>) {
        self.soundcloud = soundcloud::cancel_auth(&self.paths.soundcloud_state());
        self.soundcloud_busy = false;
        cx.notify();
    }

    pub fn disconnect_soundcloud(&mut self, cx: &mut Context<Self>) {
        self.soundcloud = soundcloud::disconnect(&self.paths.soundcloud_state());
        self.soundcloud_busy = false;
        self.soundcloud_collections.clear();
        self.soundcloud_collections_loaded = false;
        self.soundcloud_collections_error = None;
        self.soundcloud_tracks.clear();
        self.soundcloud_track_index.clear();
        self.soundcloud_loading_collection = None;
        self.soundcloud_liked_ids.clear();
        self.soundcloud_comments.clear();
        self.soundcloud_comments_inflight.clear();
        crate::telemetry::track(
            &self.library,
            "integration_disconnected",
            crate::telemetry::props([("provider", serde_json::Value::from("soundcloud"))]),
            cx,
        );
        cx.emit(IntegrationsEvent::Toast {
            text: "Disconnected SoundCloud.".into(),
            tone: Tone::Info,
        });
        cx.notify();
    }

    pub fn refresh_soundcloud_collections(&mut self, cx: &mut Context<Self>) {
        if !self.soundcloud.connected || self.soundcloud_collections_loading {
            return;
        }
        self.soundcloud_collections_loading = true;
        self.soundcloud_collections_error = None;
        cx.notify();
        let state_path = self.paths.soundcloud_state();
        let visible = self
            .library
            .read(cx)
            .shell()
            .settings
            .soundcloud
            .visible_collections
            .clone();
        let task = cx
            .background_executor()
            .spawn(async move { soundcloud::get_collections(&state_path, &visible) });
        self._sc_collections_task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.soundcloud_collections_loading = false;
                this.soundcloud_collections_loaded = true;
                match result {
                    Ok(collections) => {
                        this.soundcloud_collections = collections;
                        this.soundcloud_collections_error = None;
                    }
                    Err(error) => {
                        this.soundcloud_collections_error = Some(error.to_string());
                        cx.emit(IntegrationsEvent::Toast {
                            text: format!("Could not load SoundCloud collections: {error}"),
                            tone: Tone::Error,
                        });
                    }
                }
                cx.notify();
            });
        }));
    }

    pub fn ensure_soundcloud_collection_loaded(
        &mut self,
        collection_id: &str,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.soundcloud.connected
            || collection_id == playhead_model::soundcloud::SEARCH_COLLECTION_ID
            || collection_id == playhead_model::soundcloud::STATION_COLLECTION_ID
        {
            return;
        }
        if !force
            && (self.soundcloud_tracks.contains_key(collection_id)
                || self.soundcloud_loading_collection.as_deref() == Some(collection_id))
        {
            return;
        }
        let cid = collection_id.to_string();
        self.soundcloud_loading_collection = Some(cid.clone());
        cx.notify();
        let state_path = self.paths.soundcloud_state();
        let artwork_dir = self.paths.artwork();
        let task = cx.background_executor().spawn({
            let cid = cid.clone();
            async move {
                soundcloud::get_collection_tracks(&state_path, &cid)
                    .map(|records| map_soundcloud_tracks(records, &artwork_dir))
            }
        });
        self._sc_tracks_task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.soundcloud_loading_collection.as_deref() == Some(cid.as_str()) {
                    this.soundcloud_loading_collection = None;
                }
                match result {
                    Ok(tracks) => {
                        for track in &tracks {
                            this.soundcloud_track_index
                                .insert(track.id.clone(), track.clone());
                        }
                        this.soundcloud_tracks.insert(cid.clone(), tracks.clone());
                        // Prefetch artwork for the first 30 visible tracks lazily.
                        for track in tracks.iter().take(30) {
                            this.prefetch_soundcloud_artwork(track, Some(&cid), cx);
                        }
                        cx.emit(IntegrationsEvent::SoundCloudTracksUpdated(cid));
                    }
                    Err(error) => {
                        cx.emit(IntegrationsEvent::Toast {
                            text: format!("Could not load SoundCloud tracks: {error}"),
                            tone: Tone::Error,
                        });
                    }
                }
                cx.notify();
            });
        }));
    }

    /// Resolves a SoundCloud `LibraryTrack` into a playable stream on a background thread.
    pub fn resolve_soundcloud_stream(
        &self,
        track: &LibraryTrack,
        cx: &App,
    ) -> Task<playhead_core::Result<ResolvedStream>> {
        let state_path = self.paths.soundcloud_state();
        let sc = track.soundcloud.clone();
        let fallback_id = track
            .id
            .strip_prefix("soundcloud:")
            .unwrap_or(&track.id)
            .to_string();
        cx.background_executor().spawn(async move {
            let (id_or_urn, stream_url, track_auth, transcodings) = match sc {
                Some(info) => {
                    let urn = info
                        .extra
                        .get("urn")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| {
                            if info.id > 0.0 {
                                (info.id as u64).to_string()
                            } else {
                                fallback_id
                            }
                        });
                    let stream_url = info
                        .extra
                        .get("streamUrl")
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    let track_auth = info
                        .extra
                        .get("trackAuthorization")
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    let transcodings: Vec<SoundCloudTranscoding> = info
                        .extra
                        .get("transcodings")
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default();
                    (urn, stream_url, track_auth, transcodings)
                }
                None => (fallback_id, None, None, Vec::new()),
            };
            soundcloud::resolve_stream(
                &state_path,
                &id_or_urn,
                stream_url.as_deref(),
                track_auth.as_deref(),
                &transcodings,
            )
        })
    }

    /// Lazily downloads a SoundCloud track's cover image into the local artwork cache so `Artwork`
    /// renders it cleanly without external runtime fetches during paint.
    pub fn prefetch_soundcloud_artwork(
        &mut self,
        track: &LibraryTrack,
        collection_id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if track.artwork_file().is_some() {
            return;
        }
        let Some(url) = track
            .soundcloud
            .as_ref()
            .and_then(|sc| sc.artwork_url.clone())
            .filter(|u| !u.is_empty())
        else {
            return;
        };
        if !self.soundcloud_artwork_inflight.insert(track.id.clone()) {
            return;
        }
        let track_id = track.id.clone();
        let sc_key = soundcloud_artwork_key(&track_id);
        let artwork_dir = self.paths.artwork();
        let collection_id = collection_id.map(str::to_string);
        let task = cx.background_executor().spawn(async move {
            let resp = http_client::send(&HttpRequest::get(&url).timeout(Duration::from_secs(10)))
                .ok()?;
            if !(200..300).contains(&resp.status) || resp.body.is_empty() {
                return None;
            }
            artwork::write_artwork(&artwork_dir, &sc_key, &resp.body).ok()
        });
        cx.spawn(async move |this, cx| {
            let saved = task.await;
            let _ = this.update(cx, |this, cx| {
                this.soundcloud_artwork_inflight.remove(&track_id);
                let Some(path) = saved else { return };
                let art = LibraryArtwork {
                    mime_type: "image/png".into(),
                    src: Some(ids::artwork_src(&path.to_string_lossy())),
                    data_url: None,
                    extra: Extra::default(),
                };
                if let Some(indexed) = this.soundcloud_track_index.get_mut(&track_id) {
                    indexed.artwork = Some(art.clone());
                }
                for list in this.soundcloud_tracks.values_mut() {
                    for item in list.iter_mut() {
                        if item.id == track_id {
                            item.artwork = Some(art.clone());
                        }
                    }
                }
                if let Some(cid) = collection_id {
                    cx.emit(IntegrationsEvent::SoundCloudTracksUpdated(cid));
                }
                cx.notify();
            });
        })
        .detach();
    }

    // -------------------------------------------------------------------------
    // Observers: Library (favorites & SoundCloud settings) + Playback (scrobble)
    // -------------------------------------------------------------------------

    fn on_library_changed(&mut self, cx: &mut Context<Self>) {
        let (sc_enabled, sc_visible, sc_like_sync, current_favs) = {
            let lib = self.library.read(cx);
            let shell = lib.shell();
            (
                shell.settings.soundcloud.enabled,
                shell.settings.soundcloud.visible_collections.clone(),
                shell.settings.soundcloud.like_sync_enabled,
                shell
                    .favorite_track_ids
                    .iter()
                    .cloned()
                    .collect::<HashSet<_>>(),
            )
        };

        // Reload SoundCloud collections if enabled or visible collections changed.
        if sc_enabled != self.last_sc_enabled || sc_visible != self.last_sc_visible {
            self.last_sc_enabled = sc_enabled;
            self.last_sc_visible = sc_visible;
            if sc_enabled && self.soundcloud.connected {
                self.refresh_soundcloud_collections(cx);
            }
        }
        if sc_like_sync != self.last_sc_like_sync {
            self.last_sc_like_sync = sc_like_sync;
            self.refresh_soundcloud_likes(cx);
        }

        // Sync loved/unloved tracks to Last.fm when connected, and track favorite telemetry.
        if current_favs != self.prev_favorites {
            let added: Vec<String> = current_favs
                .difference(&self.prev_favorites)
                .cloned()
                .collect();
            let removed: Vec<String> = self
                .prev_favorites
                .difference(&current_favs)
                .cloned()
                .collect();
            for id in &added {
                crate::telemetry::track(&self.library, "track_favorited", Default::default(), cx);
                if self.lastfm.connected {
                    self.send_lastfm_love(id, true, cx);
                }
            }
            for id in &removed {
                crate::telemetry::track(&self.library, "track_unfavorited", Default::default(), cx);
                if self.lastfm.connected {
                    self.send_lastfm_love(id, false, cx);
                }
            }
            self.prev_favorites = current_favs;
        }
    }

    fn send_lastfm_love(&self, track_id: &str, loved: bool, cx: &mut Context<Self>) {
        let track = self
            .library
            .read(cx)
            .store()
            .track(track_id)
            .ok()
            .flatten()
            .or_else(|| self.soundcloud_track_index.get(track_id).cloned());
        let Some(track) = track else { return };
        let Some(payload) = track_to_payload(&track) else {
            return;
        };
        let state_path = self.paths.lastfm_state();
        let queue_path = self.paths.lastfm_queue();
        let task = cx
            .background_executor()
            .spawn(async move { lastfm::set_love(&state_path, &queue_path, &payload, loved) });
        cx.spawn(async move |this, cx| {
            if let Ok(queued) = task.await {
                let _ = this.update(cx, |this, cx| {
                    if this.lastfm.queued_actions != queued {
                        this.lastfm.queued_actions = queued;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn on_playback_changed(&mut self, cx: &mut Context<Self>) {
        if !self.lastfm.connected && self.listenbrainz.account.is_none() {
            return;
        }
        let Some(playback) = self.playback.clone() else {
            return;
        };
        self.track_listenbrainz(&playback, cx);
        if !self.lastfm.connected {
            return;
        }
        let Some(tracker) = ScrobbleTracker::update(&mut self.scrobble, playback.read(cx)) else {
            return;
        };
        if tracker.now_playing_due() {
            let state_path = self.paths.lastfm_state();
            let payload = tracker.payload.clone();
            cx.background_executor()
                .spawn(async move {
                    if let Err(error) = lastfm::update_now_playing(&state_path, &payload) {
                        log::warn!("Last.fm now playing failed: {error}");
                    }
                })
                .detach();
        }

        if self
            .library
            .read(cx)
            .shell()
            .settings
            .lastfm
            .scrobbling_enabled
            && tracker.listen_due(lastfm::scrobble_threshold_secs(tracker.duration))
        {
            let state_path = self.paths.lastfm_state();
            let queue_path = self.paths.lastfm_queue();
            let payload = tracker.payload.clone();
            let ts = tracker.started_at_unix;
            let task = cx
                .background_executor()
                .spawn(async move { lastfm::scrobble(&state_path, &queue_path, &payload, ts) });
            cx.spawn(async move |this, cx| {
                if let Ok(queued) = task.await {
                    let _ = this.update(cx, |this, cx| {
                        if this.lastfm.queued_actions != queued {
                            this.lastfm.queued_actions = queued;
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        }
    }
}

fn track_to_payload(track: &LibraryTrack) -> Option<LastFmTrackPayload> {
    let artist = track.display_artist();
    if artist == "Unknown Artist" {
        return None;
    }
    LastFmTrackPayload::new(
        artist,
        track.display_title(),
        track.album.as_deref(),
        track.album_artist.as_deref(),
        track.duration,
    )
}

fn soundcloud_artwork_key(track_id: &str) -> String {
    let suffix = track_id.strip_prefix("soundcloud:").unwrap_or(track_id);
    let clean: String = suffix
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    format!("sc-{clean}")
}

fn map_soundcloud_tracks(
    records: Vec<SoundCloudTrackRecord>,
    artwork_dir: &Path,
) -> Vec<LibraryTrack> {
    records
        .into_iter()
        .map(|rec| {
            let track_id = format!("soundcloud:{}", rec.id);
            let cached_art_path = artwork_dir.join(format!("{}.png", soundcloud_artwork_key(&track_id)));
            let artwork = cached_art_path.is_file().then(|| LibraryArtwork {
                mime_type: "image/png".into(),
                src: Some(ids::artwork_src(&cached_art_path.to_string_lossy())),
                data_url: None,
                extra: Extra::default(),
            });
            let mut sc_extra = Extra::default();
            if let Some(urn) = rec.urn {
                sc_extra.insert("urn".into(), serde_json::Value::String(urn));
            }
            if let Some(stream_url) = rec.stream_url {
                sc_extra.insert("streamUrl".into(), serde_json::Value::String(stream_url));
            }
            if let Some(auth) = rec.track_authorization {
                sc_extra.insert(
                    "trackAuthorization".into(),
                    serde_json::Value::String(auth),
                );
            }
            if !rec.transcodings.is_empty() {
                if let Ok(val) = serde_json::to_value(&rec.transcodings) {
                    sc_extra.insert("transcodings".into(), val);
                }
            }
            if let Some(access) = rec.access {
                sc_extra.insert("access".into(), serde_json::Value::String(access));
            }
            if let Some(wf) = rec.waveform_url {
                sc_extra.insert("waveformUrl".into(), serde_json::Value::String(wf));
            }
            LibraryTrack {
                id: track_id.clone(),
                source: Some("soundcloud".into()),
                path: track_id,
                file_name: rec.id.to_string(),
                title: rec.title,
                artist: rec.artist,
                duration: rec.duration_secs,
                folder_id: "soundcloud".into(),
                audio_format: Some("SoundCloud".into()),
                artwork,
                soundcloud: Some(SoundCloudInfo {
                    id: rec.id as f64,
                    permalink_url: rec.permalink_url,
                    artwork_url: rec.artwork_url,
                    username: rec.username,
                    streamable: rec.streamable,
                    extra: sc_extra,
                }),
                ..Default::default()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listening_clocks_exclude_pauses_and_sleep_and_fire_once_per_service() {
        let start = Instant::now();
        let tracker = || ScrobbleTracker {
            play_id: 1,
            payload: LastFmTrackPayload::new("Example", "Test", None, None, 10.0).unwrap(),
            duration: 10.0,
            started_at_unix: 123,
            played_secs: 0.0,
            last_playing: true,
            last_tick: start,
            now_playing_sent: false,
            scrobbled: false,
        };
        let (mut lastfm, mut brainz) = (tracker(), tracker());
        for clock in [&mut lastfm, &mut brainz] {
            assert!(clock.now_playing_due());
            clock.tick(start + Duration::from_secs(3), false);
            clock.tick(start + Duration::from_secs(7), true);
            clock.tick(start + Duration::from_secs(70), true);
            assert!(!clock.now_playing_due());
            assert!(!clock.listen_due(Some(5.0)));
            clock.tick(start + Duration::from_secs(72), true);
        }
        assert!(!lastfm.listen_due(lastfm::scrobble_threshold_secs(10.0)));
        assert!(brainz.listen_due(lastfm::listen_threshold_secs(10.0)));
        lastfm.resume_scrobbling();
        assert!(!lastfm.listen_due(Some(5.0)));
        brainz.resume_scrobbling();
        brainz.tick(brainz.last_tick + Duration::from_secs(5), true);
        assert!(!brainz.listen_due(lastfm::listen_threshold_secs(10.0)));
        assert_eq!(lastfm::listen_threshold_secs(600.0), Some(240.0));
        assert_eq!(lastfm::listen_threshold_secs(0.0), None);
    }
}
