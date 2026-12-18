//! SoundCloud parity methods on `IntegrationsStore`: like sync, timed comments, playlist CRUD
//! and reordering, remote search, related-track stations, and waveform/BPM updates.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui_kit::{App, Context, Task};
use playhead_core::artwork;
use playhead_core::http_client::{self, HttpRequest};
use playhead_core::soundcloud::{
    self, SoundCloudCollection, SoundCloudComment, SoundCloudPlaylistEdit,
};
use playhead_model::actions::Tone;
use playhead_model::records::{LibraryTrack, SelectedSource, SourceType};
use playhead_model::soundcloud::{SEARCH_COLLECTION_ID, STATION_COLLECTION_ID};
use playhead_model::waveform::Waveform;

use super::{map_soundcloud_tracks, IntegrationsEvent, IntegrationsStore};

impl IntegrationsStore {
    pub fn is_soundcloud_liked(&self, track_id: &str) -> bool {
        self.soundcloud_liked_ids.contains(track_id)
    }

    pub fn soundcloud_playlists(&self) -> Vec<SoundCloudCollection> {
        self.soundcloud_collections
            .iter()
            .filter(|c| c.id.starts_with("playlist:"))
            .cloned()
            .collect()
    }

    pub fn soundcloud_comments_for(&self, track_id: &str) -> &[SoundCloudComment] {
        self.soundcloud_comments
            .get(track_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn soundcloud_comment_avatar(&self, url: &str) -> Option<std::path::PathBuf> {
        self.soundcloud_avatar_cache.get(url).cloned()
    }

    /// Loads the user's SoundCloud liked track IDs when connected & like sync is enabled.
    pub fn refresh_soundcloud_likes(&mut self, cx: &mut Context<Self>) {
        let like_sync = self
            .library
            .read(cx)
            .shell()
            .settings
            .soundcloud
            .like_sync_enabled;
        if !self.soundcloud.connected || !like_sync {
            if !self.soundcloud_liked_ids.is_empty() {
                self.soundcloud_liked_ids.clear();
                cx.notify();
            }
            return;
        }
        let state_path = self.paths.soundcloud_state();
        let artwork_dir = self.paths.artwork();
        let task = cx.background_executor().spawn(async move {
            soundcloud::get_collection_tracks(&state_path, "liked-tracks")
                .map(|records| map_soundcloud_tracks(records, &artwork_dir))
        });
        self._sc_likes_task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(tracks) = result {
                    this.soundcloud_liked_ids = tracks.iter().map(|t| t.id.clone()).collect();
                    for track in &tracks {
                        this.soundcloud_track_index
                            .entry(track.id.clone())
                            .or_insert_with(|| track.clone());
                    }
                    cx.notify();
                }
            });
        }));
    }

    /// Likes or unlikes a SoundCloud track with optimistic UI state and rollback on failure.
    pub fn sync_soundcloud_like(&mut self, track: LibraryTrack, liked: bool, cx: &mut Context<Self>) {
        let Some((sc_id, sc_urn)) = soundcloud_track_keys(&track) else {
            return;
        };
        if !self.soundcloud.connected {
            return;
        }
        self.apply_soundcloud_like_local(&track, liked, cx);
        let state_path = self.paths.soundcloud_state();
        let track_clone = track.clone();
        let task = cx.background_executor().spawn(async move {
            soundcloud::set_track_liked(&state_path, sc_id, sc_urn.as_deref(), liked)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            if let Err(error) = result {
                let _ = this.update(cx, |this, cx| {
                    this.apply_soundcloud_like_local(&track_clone, !liked, cx);
                    cx.emit(IntegrationsEvent::Toast {
                        text: format!("Could not update the like on SoundCloud: {error}"),
                        tone: Tone::Error,
                    });
                });
            }
        })
        .detach();
    }

    fn apply_soundcloud_like_local(
        &mut self,
        track: &LibraryTrack,
        liked: bool,
        cx: &mut Context<Self>,
    ) {
        if liked {
            self.soundcloud_liked_ids.insert(track.id.clone());
        } else {
            self.soundcloud_liked_ids.remove(&track.id);
        }
        if let Some(list) = self.soundcloud_tracks.get_mut("liked-tracks") {
            list.retain(|t| t.id != track.id);
            if liked {
                list.insert(0, track.clone());
            }
            cx.emit(IntegrationsEvent::SoundCloudTracksUpdated(
                "liked-tracks".into(),
            ));
        }
        for col in &mut self.soundcloud_collections {
            if col.id == "liked-tracks" {
                if let Some(count) = col.track_count.as_mut() {
                    *count = if liked {
                        count.saturating_add(1)
                    } else {
                        count.saturating_sub(1)
                    };
                }
            }
        }
        cx.notify();
    }

    /// Ensures timed comments for a SoundCloud track are loaded into cache.
    pub fn ensure_soundcloud_comments(&mut self, track: &LibraryTrack, cx: &mut Context<Self>) {
        if !self.soundcloud.connected {
            return;
        }
        let comments_enabled = self
            .library
            .read(cx)
            .shell()
            .settings
            .soundcloud
            .comments_enabled;
        if !comments_enabled {
            return;
        }
        if self.soundcloud_comments.contains_key(&track.id)
            || !self.soundcloud_comments_inflight.insert(track.id.clone())
        {
            return;
        }
        let Some((sc_id, sc_urn)) = soundcloud_track_keys(track) else {
            self.soundcloud_comments_inflight.remove(&track.id);
            return;
        };
        let track_id = track.id.clone();
        let state_path = self.paths.soundcloud_state();
        let task = cx.background_executor().spawn(async move {
            soundcloud::get_comments(&state_path, sc_id, sc_urn.as_deref())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.soundcloud_comments_inflight.remove(&track_id);
                if let Ok(comments) = result {
                    for comment in comments.iter().take(48) {
                        if let Some(url) = comment.avatar_url.as_deref() {
                            this.prefetch_comment_avatar(url, cx);
                        }
                    }
                    this.soundcloud_comments.insert(track_id, comments);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn prefetch_comment_avatar(&mut self, url: &str, cx: &mut Context<Self>) {
        if self.soundcloud_avatar_cache.contains_key(url)
            || !self.soundcloud_avatar_inflight.insert(url.to_string())
        {
            return;
        }
        let url_owned = url.to_string();
        let key = format!("sc-avatar-{}", simple_hash(&url_owned));
        let artwork_dir = self.paths.artwork();
        let cached = artwork_dir.join(format!("{key}.png"));
        if cached.is_file() {
            self.soundcloud_avatar_inflight.remove(&url_owned);
            self.soundcloud_avatar_cache.insert(url_owned, cached);
            return;
        }
        let task = cx.background_executor().spawn(async move {
            let resp =
                http_client::send(&HttpRequest::get(&url_owned).timeout(Duration::from_secs(8)))
                    .ok()?;
            if !(200..300).contains(&resp.status) || resp.body.is_empty() {
                return None;
            }
            artwork::write_artwork(&artwork_dir, &key, &resp.body).ok()
        });
        let url_key = url.to_string();
        cx.spawn(async move |this, cx| {
            let saved = task.await;
            let _ = this.update(cx, |this, cx| {
                this.soundcloud_avatar_inflight.remove(&url_key);
                if let Some(path) = saved {
                    this.soundcloud_avatar_cache.insert(url_key, path);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Posts a comment pinned at `time_secs` on a SoundCloud track and appends it locally.
    pub fn post_soundcloud_comment(
        &mut self,
        track: LibraryTrack,
        body: String,
        time_secs: f64,
        cx: &mut Context<Self>,
    ) -> Task<playhead_core::Result<SoundCloudComment>> {
        let Some((sc_id, sc_urn)) = soundcloud_track_keys(&track) else {
            return Task::ready(Err(playhead_core::CoreError::Other(
                "Not a SoundCloud track.".into(),
            )));
        };
        let state_path = self.paths.soundcloud_state();
        let track_id = track.id.clone();
        let task = cx.background_executor().spawn(async move {
            soundcloud::post_comment(&state_path, sc_id, sc_urn.as_deref(), &body, time_secs)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            match result {
                Ok(comment) => {
                    let _ = this.update(cx, |this, cx| {
                        if let Some(url) = comment.avatar_url.as_deref() {
                            this.prefetch_comment_avatar(url, cx);
                        }
                        let entry = this.soundcloud_comments.entry(track_id).or_default();
                        entry.push(comment.clone());
                        entry.sort_by(|a, b| a.time.total_cmp(&b.time));
                        crate::telemetry::track(
                            &this.library,
                            "soundcloud_comment_posted",
                            Default::default(),
                            cx,
                        );
                        cx.notify();
                    });
                    Ok(comment)
                }
                Err(error) => {
                    let _ = this.update(cx, |_, cx| {
                        cx.emit(IntegrationsEvent::Toast {
                            text: format!("Could not post the comment: {error}"),
                            tone: Tone::Error,
                        });
                    });
                    Err(error)
                }
            }
        })
    }

    /// Fetches normalized waveform peaks for a SoundCloud track from its `waveformUrl`.
    pub fn fetch_soundcloud_waveform(
        &self,
        track: &LibraryTrack,
        cx: &App,
    ) -> Task<Option<Waveform>> {
        let Some((sc_id, _)) = soundcloud_track_keys(track) else {
            return Task::ready(None);
        };
        let waveform_url = track
            .soundcloud
            .as_ref()
            .and_then(|info| info.extra.get("waveformUrl"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let state_path = self.paths.soundcloud_state();
        cx.background_executor().spawn(async move {
            let peaks = soundcloud::get_waveform_peaks(&state_path, sc_id, waveform_url.as_deref())?;
            Some(Waveform::from_channel(peaks))
        })
    }

    /// Stores a detected BPM on a cached SoundCloud track across the index and loaded collections.
    pub fn set_soundcloud_track_bpm(
        &mut self,
        track_id: &str,
        bpm: f64,
        cx: &mut Context<Self>,
    ) {
        if let Some(track) = self.soundcloud_track_index.get_mut(track_id) {
            track.bpm = Some(bpm);
            track.bpm_source = Some("analysis".into());
        }
        let mut touched = Vec::new();
        for (cid, list) in &mut self.soundcloud_tracks {
            let mut changed = false;
            for track in list.iter_mut() {
                if track.id == track_id {
                    track.bpm = Some(bpm);
                    track.bpm_source = Some("analysis".into());
                    changed = true;
                }
            }
            if changed {
                touched.push(cid.clone());
            }
        }
        for cid in touched {
            cx.emit(IntegrationsEvent::SoundCloudTracksUpdated(cid));
        }
        cx.notify();
    }

    /// Searches SoundCloud tracks on a background thread and maps them to `LibraryTrack`s.
    pub fn search_soundcloud_tracks(
        &self,
        query: String,
        cx: &App,
    ) -> Task<playhead_core::Result<Vec<LibraryTrack>>> {
        let state_path = self.paths.soundcloud_state();
        let artwork_dir = self.paths.artwork();
        cx.background_executor().spawn(async move {
            soundcloud::search_tracks(&state_path, &query)
                .map(|records| map_soundcloud_tracks(records, &artwork_dir))
        })
    }

    /// Indexes SoundCloud search results into the virtual `"search"` collection so playing one
    /// queues the rest of the results, matching Electron's `soundcloudSearchCollectionId`.
    pub fn store_soundcloud_search_results(
        &mut self,
        results: Vec<LibraryTrack>,
        cx: &mut Context<Self>,
    ) -> Vec<String> {
        let incoming_ids: HashSet<&str> = results.iter().map(|t| t.id.as_str()).collect();
        let mut combined: Vec<LibraryTrack> = self
            .soundcloud_tracks
            .get(SEARCH_COLLECTION_ID)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|t| !incoming_ids.contains(t.id.as_str()))
            .collect();
        for track in &results {
            self.soundcloud_track_index
                .insert(track.id.clone(), track.clone());
            self.prefetch_soundcloud_artwork(track, Some(SEARCH_COLLECTION_ID), cx);
        }
        combined.extend(results);
        let ids: Vec<String> = combined.iter().map(|t| t.id.clone()).collect();
        self.soundcloud_tracks
            .insert(SEARCH_COLLECTION_ID.into(), combined);
        cx.emit(IntegrationsEvent::SoundCloudTracksUpdated(
            SEARCH_COLLECTION_ID.into(),
        ));
        cx.notify();
        ids
    }

    /// Fetches related tracks for a SoundCloud seed track and emits a station-ready event.
    pub fn start_soundcloud_station(
        &mut self,
        seed: LibraryTrack,
        autoplay_first_related: bool,
        cx: &mut Context<Self>,
    ) {
        let Some((sc_id, sc_urn)) = soundcloud_track_keys(&seed) else {
            return;
        };
        if !self.soundcloud.connected {
            cx.emit(IntegrationsEvent::Toast {
                text: "Connect SoundCloud first.".into(),
                tone: Tone::Info,
            });
            return;
        }
        let state_path = self.paths.soundcloud_state();
        let artwork_dir = self.paths.artwork();
        let seed_title = seed.display_title().to_string();
        let task = cx.background_executor().spawn(async move {
            soundcloud::get_related_tracks(&state_path, sc_id, sc_urn.as_deref())
                .map(|records| map_soundcloud_tracks(records, &artwork_dir))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(related) => {
                    let filtered: Vec<LibraryTrack> = related
                        .into_iter()
                        .filter(|t| t.id != seed.id)
                        .collect();
                    if filtered.is_empty() {
                        cx.emit(IntegrationsEvent::Toast {
                            text: format!("No related SoundCloud tracks found for {seed_title}."),
                            tone: Tone::Info,
                        });
                        return;
                    }
                    let mut station = Vec::with_capacity(filtered.len() + 1);
                    if !autoplay_first_related {
                        station.push(seed.clone());
                    }
                    station.extend(filtered);
                    for track in &station {
                        this.soundcloud_track_index
                            .insert(track.id.clone(), track.clone());
                    }
                    for track in station.iter().take(20) {
                        this.prefetch_soundcloud_artwork(track, Some(STATION_COLLECTION_ID), cx);
                    }
                    let ids: Vec<String> = station.iter().map(|t| t.id.clone()).collect();
                    let start_id = ids[0].clone();
                    this.soundcloud_tracks
                        .insert(STATION_COLLECTION_ID.into(), station);
                    cx.emit(IntegrationsEvent::SoundCloudTracksUpdated(
                        STATION_COLLECTION_ID.into(),
                    ));
                    cx.emit(IntegrationsEvent::PlaySoundCloudStation {
                        start_id,
                        track_ids: ids,
                    });
                    crate::telemetry::track(
                        &this.library,
                        "soundcloud_station_started",
                        crate::telemetry::props([(
                            "auto",
                            serde_json::Value::Bool(autoplay_first_related),
                        )]),
                        cx,
                    );
                    cx.emit(IntegrationsEvent::Toast {
                        text: format!("Started related station from {seed_title}"),
                        tone: Tone::Success,
                    });
                    cx.notify();
                }
                Err(error) => {
                    cx.emit(IntegrationsEvent::Toast {
                        text: format!("Could not load related tracks: {error}"),
                        tone: Tone::Error,
                    });
                }
            });
        })
        .detach();
    }

    // -------------------------------------------------------------------------
    // SoundCloud playlist CRUD & reorder
    // -------------------------------------------------------------------------

    fn to_soundcloud_ids(&self, track_ids: &[String]) -> Vec<u64> {
        track_ids
            .iter()
            .filter_map(|id| {
                self.soundcloud_track_index
                    .get(id)
                    .and_then(soundcloud_track_keys)
                    .map(|(sc_id, _)| sc_id)
                    .or_else(|| id.strip_prefix("soundcloud:").and_then(|s| s.parse().ok()))
            })
            .collect()
    }

    fn store_playlist_tracks(
        &mut self,
        collection_id: &str,
        tracks: Vec<LibraryTrack>,
        cx: &mut Context<Self>,
    ) {
        let count = tracks.len() as u64;
        for track in &tracks {
            self.soundcloud_track_index
                .insert(track.id.clone(), track.clone());
        }
        self.soundcloud_tracks
            .insert(collection_id.to_string(), tracks);
        for col in &mut self.soundcloud_collections {
            if col.id == collection_id {
                col.track_count = Some(count);
            }
        }
        cx.emit(IntegrationsEvent::SoundCloudTracksUpdated(
            collection_id.to_string(),
        ));
        cx.notify();
    }

    pub fn create_soundcloud_playlist(
        &mut self,
        title: String,
        track_ids: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let sc_ids = self.to_soundcloud_ids(&track_ids);
        let state_path = self.paths.soundcloud_state();
        let task = cx
            .background_executor()
            .spawn(async move { soundcloud::create_playlist(&state_path, &title, &sc_ids) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(collection) => {
                    let created_title = collection.title.clone();
                    let created_count = collection.track_count.unwrap_or(0);
                    let playlists: Vec<_> = this
                        .soundcloud_collections
                        .iter()
                        .filter(|c| c.id.starts_with("playlist:"))
                        .cloned()
                        .collect();
                    let others: Vec<_> = this
                        .soundcloud_collections
                        .iter()
                        .filter(|c| !c.id.starts_with("playlist:"))
                        .cloned()
                        .collect();
                    let mut next = Vec::with_capacity(this.soundcloud_collections.len() + 1);
                    next.push(collection);
                    next.extend(playlists);
                    next.extend(others);
                    this.soundcloud_collections = next;
                    crate::telemetry::track(
                        &this.library,
                        "soundcloud_playlist_created",
                        crate::telemetry::props([(
                            "track_count",
                            serde_json::Value::from(created_count),
                        )]),
                        cx,
                    );
                    cx.emit(IntegrationsEvent::Toast {
                        text: format!("Created {created_title} on SoundCloud (private)"),
                        tone: Tone::Success,
                    });
                    cx.notify();
                }
                Err(error) => {
                    cx.emit(IntegrationsEvent::Toast {
                        text: format!("Could not create the SoundCloud playlist: {error}"),
                        tone: Tone::Error,
                    });
                }
            });
        })
        .detach();
    }

    pub fn rename_soundcloud_playlist(
        &mut self,
        collection_id: String,
        title: String,
        cx: &mut Context<Self>,
    ) {
        let previous = self
            .soundcloud_collection_title(&collection_id)
            .map(str::to_string);
        for col in &mut self.soundcloud_collections {
            if col.id == collection_id {
                col.title = title.clone();
            }
        }
        cx.notify();
        let state_path = self.paths.soundcloud_state();
        let cid = collection_id.clone();
        let task = cx
            .background_executor()
            .spawn(async move { soundcloud::rename_playlist(&state_path, &cid, &title) });
        cx.spawn(async move |this, cx| {
            if let Err(error) = task.await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(prev) = previous {
                        for col in &mut this.soundcloud_collections {
                            if col.id == collection_id {
                                col.title = prev.clone();
                            }
                        }
                    }
                    cx.emit(IntegrationsEvent::Toast {
                        text: format!("Could not rename the SoundCloud playlist: {error}"),
                        tone: Tone::Error,
                    });
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn delete_soundcloud_playlist(&mut self, collection_id: String, cx: &mut Context<Self>) {
        let title = self
            .soundcloud_collection_title(&collection_id)
            .unwrap_or("playlist")
            .to_string();
        let state_path = self.paths.soundcloud_state();
        let cid = collection_id.clone();
        let task = cx
            .background_executor()
            .spawn(async move { soundcloud::delete_playlist(&state_path, &cid) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => {
                    this.soundcloud_collections.retain(|c| c.id != collection_id);
                    this.soundcloud_tracks.remove(&collection_id);
                    let library = this.library.clone();
                    let was_selected = library
                        .read(cx)
                        .shell()
                        .selected_source
                        .as_ref()
                        .is_some_and(|s| {
                            s.kind == SourceType::Soundcloud
                                && s.id.as_deref() == Some(collection_id.as_str())
                        });
                    if was_selected {
                        let fallback = library
                            .read(cx)
                            .shell()
                            .folders
                            .first()
                            .map(|f| SelectedSource::new(SourceType::Folder, Some(f.id.clone())))
                            .unwrap_or_else(|| SelectedSource::new(SourceType::LibraryTracks, None));
                        library.update(cx, |lib, cx| lib.select(fallback, cx));
                    }
                    cx.emit(IntegrationsEvent::Toast {
                        text: format!("Deleted {title} from SoundCloud"),
                        tone: Tone::Success,
                    });
                    cx.notify();
                }
                Err(error) => {
                    cx.emit(IntegrationsEvent::Toast {
                        text: format!("Could not delete the SoundCloud playlist: {error}"),
                        tone: Tone::Error,
                    });
                }
            });
        })
        .detach();
    }

    pub fn add_tracks_to_soundcloud_playlist(
        &mut self,
        track_ids: Vec<String>,
        collection_id: String,
        cx: &mut Context<Self>,
    ) {
        let sc_ids = self.to_soundcloud_ids(&track_ids);
        if sc_ids.is_empty() {
            cx.emit(IntegrationsEvent::Toast {
                text: "Only SoundCloud tracks can be added to SoundCloud playlists.".into(),
                tone: Tone::Info,
            });
            return;
        }
        let playlist_title = self
            .soundcloud_collection_title(&collection_id)
            .unwrap_or("playlist")
            .to_string();
        let state_path = self.paths.soundcloud_state();
        let artwork_dir = self.paths.artwork();
        let cid = collection_id.clone();
        let edit = SoundCloudPlaylistEdit::Add { track_ids: sc_ids };
        let task = cx.background_executor().spawn(async move {
            soundcloud::edit_playlist(&state_path, &cid, &edit)
                .map(|(changed, recs)| (changed, map_soundcloud_tracks(recs, &artwork_dir)))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok((added, tracks)) => {
                    this.store_playlist_tracks(&collection_id, tracks, cx);
                    let (text, tone) = if added == 0 {
                        (format!("Already in {playlist_title}"), Tone::Info)
                    } else {
                        let noun = if added == 1 { "track" } else { "tracks" };
                        (format!("Added {added} {noun} to {playlist_title}"), Tone::Success)
                    };
                    cx.emit(IntegrationsEvent::Toast { text, tone });
                }
                Err(error) => {
                    cx.emit(IntegrationsEvent::Toast {
                        text: format!("Could not update the SoundCloud playlist: {error}"),
                        tone: Tone::Error,
                    });
                }
            });
        })
        .detach();
    }

    pub fn remove_tracks_from_soundcloud_playlist(
        &mut self,
        collection_id: String,
        track_ids: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let sc_ids = self.to_soundcloud_ids(&track_ids);
        if sc_ids.is_empty() {
            return;
        }
        let playlist_title = self
            .soundcloud_collection_title(&collection_id)
            .unwrap_or("playlist")
            .to_string();
        let state_path = self.paths.soundcloud_state();
        let artwork_dir = self.paths.artwork();
        let cid = collection_id.clone();
        let edit = SoundCloudPlaylistEdit::Remove { track_ids: sc_ids };
        let task = cx.background_executor().spawn(async move {
            soundcloud::edit_playlist(&state_path, &cid, &edit)
                .map(|(changed, recs)| (changed, map_soundcloud_tracks(recs, &artwork_dir)))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok((removed, tracks)) => {
                    this.store_playlist_tracks(&collection_id, tracks, cx);
                    let noun = if removed == 1 { "track" } else { "tracks" };
                    cx.emit(IntegrationsEvent::Toast {
                        text: format!("Removed {removed} {noun} from {playlist_title}"),
                        tone: Tone::Success,
                    });
                }
                Err(error) => {
                    cx.emit(IntegrationsEvent::Toast {
                        text: format!("Could not update the SoundCloud playlist: {error}"),
                        tone: Tone::Error,
                    });
                }
            });
        })
        .detach();
    }

    pub fn reorder_soundcloud_playlist(
        &mut self,
        collection_id: String,
        track_ids: Vec<String>,
        target_track_id: String,
        after: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(target_sc) = self
            .to_soundcloud_ids(std::slice::from_ref(&target_track_id))
            .into_iter()
            .next()
        else {
            return;
        };
        let sc_ids = self.to_soundcloud_ids(&track_ids);
        let Some(previous) = self.soundcloud_tracks.get(&collection_id).cloned() else {
            return;
        };
        let edit = SoundCloudPlaylistEdit::Move {
            track_ids: sc_ids,
            target_track_id: target_sc,
            after,
        };
        let by_sc_id: HashMap<u64, LibraryTrack> = previous
            .iter()
            .filter_map(|t| soundcloud_track_keys(t).map(|(id, _)| (id, t.clone())))
            .collect();
        let current_ids: Vec<u64> = previous
            .iter()
            .filter_map(|t| soundcloud_track_keys(t).map(|(id, _)| id))
            .collect();
        let reordered: Vec<LibraryTrack> = soundcloud::apply_playlist_edit(&current_ids, &edit)
            .into_iter()
            .filter_map(|id| by_sc_id.get(&id).cloned())
            .collect();
        self.store_playlist_tracks(&collection_id, reordered, cx);

        let state_path = self.paths.soundcloud_state();
        let artwork_dir = self.paths.artwork();
        let cid = collection_id.clone();
        let task = cx.background_executor().spawn(async move {
            soundcloud::edit_playlist(&state_path, &cid, &edit)
                .map(|(_, recs)| map_soundcloud_tracks(recs, &artwork_dir))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(tracks) => this.store_playlist_tracks(&collection_id, tracks, cx),
                Err(error) => {
                    this.store_playlist_tracks(&collection_id, previous, cx);
                    cx.emit(IntegrationsEvent::Toast {
                        text: format!("Could not reorder the SoundCloud playlist: {error}"),
                        tone: Tone::Error,
                    });
                }
            });
        })
        .detach();
    }
}

pub fn soundcloud_track_keys(track: &LibraryTrack) -> Option<(u64, Option<String>)> {
    let info = track.soundcloud.as_ref()?;
    let id = if info.id > 0.0 {
        info.id as u64
    } else {
        track.id.strip_prefix("soundcloud:")?.parse().ok()?
    };
    let urn = info
        .extra
        .get("urn")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Some((id, urn))
}

fn simple_hash(input: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}
