//! Lyrics for the playing track while the Lyrics panel is open (`use-track-lyrics.ts` and
//! `lyrics-ipc.ts`): loaded off the UI thread, reloaded when the track, its `.lrc` beside it or
//! the chosen file changes, and a chosen file remembered per track.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures::channel::mpsc::unbounded;
use futures::StreamExt;
use gpui_kit::{Context, Entity, PathPromptOptions, Subscription, Task};
use playhead_core::watch::FileWatcher;
use playhead_model::lyrics::{self, TrackLyrics};
use playhead_model::records::LibraryTrack;

use super::{LibraryEvent, LibraryStore, PlaybackStore};

/// Electron's lyrics watcher waits this long after the last change.
const QUIET_PERIOD: Duration = Duration::from_millis(250);

pub struct LyricsStore {
    library: Entity<LibraryStore>,
    playback: Entity<PlaybackStore>,
    open: bool,
    track: Option<LibraryTrack>,
    result: Option<TrackLyrics>,
    loading: bool,
    choosing: bool,
    error: Option<String>,
    load: Option<Task<()>>,
    watcher: Option<FileWatcher>,
    _watch_events: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl LyricsStore {
    pub fn new(
        library: Entity<LibraryStore>,
        playback: Entity<PlaybackStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![
            // Picking something in the sidebar goes back to the list, as in Electron.
            cx.subscribe(&library, |this, _, event, cx| {
                if matches!(event, LibraryEvent::SourceChanged) {
                    this.close(cx);
                }
            }),
            // Turning Lyrics off in Settings closes the panel.
            cx.observe(&library, |this, library, cx| {
                if this.open && !library.read(cx).shell().settings.appearance.tools.lyrics {
                    this.close(cx);
                }
            }),
            cx.observe(&playback, |this, playback, cx| {
                let id = playback.read(cx).track().map(|track| track.id.clone());
                if this.open && this.track.as_ref().map(|track| &track.id) != id.as_ref() {
                    this.reload_track(cx);
                }
            }),
        ];
        Self {
            library,
            playback,
            open: false,
            track: None,
            result: None,
            loading: false,
            choosing: false,
            error: None,
            load: None,
            watcher: None,
            _watch_events: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn track(&self) -> Option<&LibraryTrack> {
        self.track.as_ref()
    }

    /// The track is a local file, so it can have lyrics.
    pub fn local(&self) -> bool {
        self.track
            .as_ref()
            .is_some_and(|track| !track.is_soundcloud())
    }

    pub fn result(&self) -> Option<&TrackLyrics> {
        self.result.as_ref()
    }

    pub fn loading(&self) -> bool {
        self.loading
    }

    pub fn choosing(&self) -> bool {
        self.choosing
    }

    /// A problem loading or choosing, else the result's own.
    pub fn message(&self) -> Option<&str> {
        self.error.as_deref().or_else(|| {
            self.result
                .as_ref()
                .and_then(|result| result.error.as_deref())
        })
    }

    /// Opens or closes the panel. Nothing opens while Lyrics is off in Settings.
    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.close(cx);
        } else if self
            .library
            .read(cx)
            .shell()
            .settings
            .appearance
            .tools
            .lyrics
        {
            self.open = true;
            crate::telemetry::track(
                &self.library,
                "lyrics_toggled",
                crate::telemetry::props([("open", serde_json::Value::Bool(true))]),
                cx,
            );
            self.reload_track(cx);
        }
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        self.watcher = None;
        self._watch_events = None;
        self.load = None;
        cx.notify();
    }

    fn reload_track(&mut self, cx: &mut Context<Self>) {
        self.track = self.playback.read(cx).track().cloned();
        self.result = None;
        self.error = None;
        self.loading = self.local();
        self.watch(cx);
        self.refresh(cx);
    }

    fn selections_path(&self, cx: &Context<Self>) -> PathBuf {
        self.library.read(cx).paths().lyrics_files()
    }

    /// Loads the lyrics again (Reload lyrics, Retry, or a file changed).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(track) = self
            .track
            .clone()
            .filter(|_| self.local() && !self.choosing)
        else {
            self.loading = false;
            cx.notify();
            return;
        };
        let selections = self.selections_path(cx);
        let task = cx.background_executor().spawn(async move {
            let chosen = lyrics::read_selections(&selections).remove(&track.id);
            lyrics::load_track_lyrics(Path::new(&track.path), chosen.as_deref())
        });
        let id = self.track.as_ref().map(|track| track.id.clone());
        self.load = Some(cx.spawn(async move |this, cx| {
            let loaded = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.track.as_ref().map(|track| &track.id) != id.as_ref() {
                    return;
                }
                match loaded {
                    Ok(result) => {
                        this.result = Some(result);
                        this.error = None;
                    }
                    Err(message) => this.error = Some(message),
                }
                this.loading = false;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Opens a file picker for an `.lrc` file.
    pub fn choose_file(&mut self, cx: &mut Context<Self>) {
        if !self.local() || self.choosing {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose lyrics".into()),
        });
        self.choosing = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let picked = match paths.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let _ = this.update(cx, |this, cx| {
                this.choosing = false;
                match picked {
                    Some(path) => this.use_file(Some(path), cx),
                    None => cx.notify(),
                }
            });
        })
        .detach();
    }

    /// Uses `file` for this track, or with `None` goes back to automatic lyrics.
    pub fn use_file(&mut self, file: Option<PathBuf>, cx: &mut Context<Self>) {
        let Some(track) = self
            .track
            .clone()
            .filter(|_| self.local() && !self.choosing)
        else {
            return;
        };
        self.choosing = true;
        self.error = None;
        cx.notify();
        let selections = self.selections_path(cx);
        let task = cx.background_executor().spawn(async move {
            if let Some(file) = &file {
                lyrics::read_lyrics_file(file)?;
            }
            lyrics::write_selection(&selections, &track.id, file.as_deref())
                .map_err(|_| "Couldn't save the lyrics choice. Try again.".to_string())
        });
        cx.spawn(async move |this, cx| {
            let saved = task.await;
            let _ = this.update(cx, |this, cx| {
                this.choosing = false;
                match saved {
                    Ok(()) => {
                        this.watch(cx);
                        this.refresh(cx);
                    }
                    Err(message) => {
                        this.error = Some(message);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// A file dropped on the panel: one `.lrc` is used, anything else explains itself.
    pub fn drop_files(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if !self.local() {
            return;
        }
        let lrc = |path: &PathBuf| {
            path.extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("lrc"))
        };
        match paths {
            [path] if lrc(path) => self.use_file(Some(path.clone()), cx),
            _ => {
                self.error = Some("Drop one .lrc lyrics file here.".into());
                cx.notify();
            }
        }
    }

    pub fn dismiss_error(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        cx.notify();
    }

    /// Watches the track's folder for its `.lrc`, the track itself and a chosen file.
    fn watch(&mut self, cx: &mut Context<Self>) {
        self.watcher = None;
        self._watch_events = None;
        let Some(track) = self.track.clone().filter(|_| self.local()) else {
            return;
        };
        let audio = PathBuf::from(&track.path);
        let Some(directory) = audio.parent().map(Path::to_path_buf) else {
            return;
        };
        let chosen = lyrics::read_selections(&self.selections_path(cx)).remove(&track.id);
        let mut directories = vec![directory.clone()];
        let mut exact = vec![audio.clone()];
        if let Some(chosen) = chosen {
            if let Some(parent) = chosen.parent().filter(|parent| *parent != directory) {
                directories.push(parent.to_path_buf());
            }
            exact.push(chosen);
        }
        let (sender, mut changes) = unbounded::<String>();
        let handler = Arc::new(move |_: String| {
            let _ = sender.unbounded_send(String::new());
        });
        match FileWatcher::start(
            directories,
            exact,
            Some(directory),
            Some(lyrics::sidecar_name(&audio).to_lowercase()),
            QUIET_PERIOD,
            handler,
        ) {
            Ok(watcher) => self.watcher = Some(watcher),
            Err(error) => {
                log::warn!("could not watch lyrics for {}: {error}", track.path);
                return;
            }
        }
        self._watch_events = Some(cx.spawn(async move |this, cx| {
            while changes.next().await.is_some() {
                if this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                    break;
                }
            }
        }));
    }
}
