//! Node-API bindings loaded by the Electron main process (and by vitest under Node).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use napi::bindgen_prelude::*;
use napi::threadsafe_function::{ThreadsafeFunction, ThreadsafeFunctionCallMode};
use napi_derive::napi;

use playhead_core::analysis::{self, AnalysisOptions, AnalysisResult};
use playhead_core::library::{LibraryDb, LibraryPatch};
use playhead_core::playback::{DspSettings, PlaybackEngine, PlaybackEvent};
use playhead_core::CoreError;

fn core_error(error: CoreError) -> Error {
    // The code prefix lets JS tell "unsupported" apart from I/O failures.
    Error::new(
        Status::GenericFailure,
        format!("{}: {}", error.code(), error),
    )
}

#[napi]
pub fn native_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

// ---------------------------------------------------------------------------------------------
// Analysis
// ---------------------------------------------------------------------------------------------

#[napi(object)]
pub struct AnalyzeOptions {
    pub peaks: Option<bool>,
    pub bpm: Option<bool>,
    pub key: Option<bool>,
    pub loudness: Option<bool>,
    pub fallback_duration: Option<f64>,
}

#[napi(object)]
pub struct AnalyzedKey {
    pub tonic: u32,
    pub mode: String,
    pub camelot: String,
    pub name: String,
}

#[napi(object)]
pub struct AnalyzeResult {
    pub duration: f64,
    pub sample_rate: u32,
    pub channels: u32,
    pub peaks: Option<Float32Array>,
    pub tempo: Option<f64>,
    pub bpm: Option<u32>,
    pub key: Option<AnalyzedKey>,
    pub loudness_db: Option<f64>,
}

fn jobs() -> &'static Mutex<HashMap<u32, Arc<AtomicBool>>> {
    static JOBS: OnceLock<Mutex<HashMap<u32, Arc<AtomicBool>>>> = OnceLock::new();
    JOBS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub struct AnalyzeTask {
    path: PathBuf,
    options: AnalysisOptions,
    cancel: Arc<AtomicBool>,
    job_id: Option<u32>,
}

impl Task for AnalyzeTask {
    type Output = AnalysisResult;
    type JsValue = AnalyzeResult;

    fn compute(&mut self) -> Result<Self::Output> {
        analysis::analyze_file(&self.path, self.options, &self.cancel).map_err(core_error)
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(AnalyzeResult {
            duration: output.duration,
            sample_rate: output.sample_rate,
            channels: output.channels,
            peaks: output.peaks.map(Float32Array::new),
            tempo: output.tempo,
            bpm: output.bpm,
            key: output.key.map(|key| AnalyzedKey {
                tonic: key.tonic,
                mode: key.mode.to_string(),
                camelot: key.camelot,
                name: key.name,
            }),
            loudness_db: output.loudness_db,
        })
    }

    fn finally(self, _env: Env) -> Result<()> {
        if let Some(job_id) = self.job_id {
            jobs().lock().unwrap().remove(&job_id);
        }
        Ok(())
    }
}

/// Decodes a file once and returns waveform peaks, tempo, key and loudness as requested.
/// Pass a `jobId` to be able to stop it with `cancelAnalysis`.
#[napi]
pub fn analyze_file(
    path: String,
    options: Option<AnalyzeOptions>,
    job_id: Option<u32>,
) -> AsyncTask<AnalyzeTask> {
    let options = options.unwrap_or(AnalyzeOptions {
        peaks: Some(true),
        bpm: Some(true),
        key: Some(true),
        loudness: Some(true),
        fallback_duration: None,
    });
    let cancel = Arc::new(AtomicBool::new(false));
    if let Some(job_id) = job_id {
        jobs().lock().unwrap().insert(job_id, cancel.clone());
    }
    AsyncTask::new(AnalyzeTask {
        path: PathBuf::from(path),
        options: AnalysisOptions {
            peaks: options.peaks.unwrap_or(false),
            bpm: options.bpm.unwrap_or(false),
            key: options.key.unwrap_or(false),
            loudness: options.loudness.unwrap_or(false),
            fallback_duration: options.fallback_duration.unwrap_or(0.0),
        },
        cancel,
        job_id,
    })
}

#[napi]
pub fn cancel_analysis(job_id: u32) {
    if let Some(cancel) = jobs().lock().unwrap().get(&job_id) {
        cancel.store(true, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------------------------
// Playback
// ---------------------------------------------------------------------------------------------

#[napi(object)]
pub struct NativeDspSettings {
    pub processing_enabled: bool,
    pub preamp_db: f64,
    pub gains_db: Vec<f64>,
    pub boost_gain: f64,
    pub volume: f64,
    pub muted: bool,
}

#[napi(object)]
pub struct NativePlaybackStatus {
    pub token: f64,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub advancing: f64,
    pub buffering: bool,
    pub ended: bool,
    pub peak_left: f64,
    pub peak_right: f64,
    pub limiter_reduction_db: f64,
    pub sample_rate: u32,
}

type EventListener = ThreadsafeFunction<String, (), String, Status, false, true>;

#[napi]
pub struct NativePlayer {
    engine: Option<PlaybackEngine>,
}

#[napi]
impl NativePlayer {
    #[napi(constructor)]
    pub fn new() -> Result<Self> {
        Ok(Self {
            engine: Some(PlaybackEngine::new().map_err(core_error)?),
        })
    }

    fn engine(&self) -> Result<&PlaybackEngine> {
        self.engine
            .as_ref()
            .ok_or_else(|| Error::new(Status::GenericFailure, "Player was disposed"))
    }

    /// Events arrive as JSON strings (`{"type":"loaded",...}`). The listener does not keep the
    /// process alive.
    #[napi]
    pub fn set_event_listener(&self, listener: Option<EventListener>) -> Result<()> {
        let engine = self.engine()?;
        match listener {
            None => engine.set_event_sink(None),
            Some(listener) => {
                let listener = Arc::new(listener);
                engine.set_event_sink(Some(Arc::new(move |event: PlaybackEvent| {
                    if let Ok(json) = serde_json::to_string(&event) {
                        listener.call(json, ThreadsafeFunctionCallMode::NonBlocking);
                    }
                })));
            }
        }
        Ok(())
    }

    #[napi]
    pub fn take_events(&self) -> Result<Vec<String>> {
        Ok(self
            .engine()?
            .take_events()
            .iter()
            .filter_map(|event| serde_json::to_string(event).ok())
            .collect())
    }

    #[napi]
    pub fn load(
        &self,
        path: String,
        token: f64,
        position: Option<f64>,
        fallback_duration: Option<f64>,
    ) -> Result<()> {
        self.engine()?.load(
            PathBuf::from(path),
            token as u64,
            position.unwrap_or(0.0),
            fallback_duration,
        );
        Ok(())
    }

    #[napi]
    pub fn play(&self) -> Result<()> {
        self.engine()?.play();
        Ok(())
    }

    #[napi]
    pub fn pause(&self) -> Result<()> {
        self.engine()?.pause();
        Ok(())
    }

    #[napi]
    pub fn seek(&self, seconds: f64) -> Result<()> {
        self.engine()?.seek(seconds);
        Ok(())
    }

    #[napi]
    pub fn set_rate(&self, rate: f64, preserve_pitch: bool) -> Result<()> {
        self.engine()?.set_rate(rate, preserve_pitch);
        Ok(())
    }

    #[napi]
    pub fn unload(&self) -> Result<()> {
        self.engine()?.unload();
        Ok(())
    }

    #[napi]
    pub fn set_dsp(&self, settings: NativeDspSettings) -> Result<()> {
        let mut gains_db = [0.0; 10];
        for (target, value) in gains_db.iter_mut().zip(settings.gains_db.iter()) {
            *target = *value;
        }
        self.engine()?.set_dsp(DspSettings {
            processing_enabled: settings.processing_enabled,
            preamp_db: settings.preamp_db,
            gains_db,
            boost_gain: settings.boost_gain,
            volume: settings.volume,
            muted: settings.muted,
        });
        Ok(())
    }

    #[napi]
    pub fn status(&self) -> Result<NativePlaybackStatus> {
        let status = self.engine()?.status();
        Ok(NativePlaybackStatus {
            token: status.token as f64,
            playing: status.playing,
            position: status.position,
            duration: status.duration,
            advancing: status.advancing,
            buffering: status.buffering,
            ended: status.ended,
            peak_left: status.peak_left as f64,
            peak_right: status.peak_right as f64,
            limiter_reduction_db: status.limiter_reduction_db as f64,
            sample_rate: status.sample_rate,
        })
    }

    /// Stops playback and releases the audio device and worker thread.
    #[napi]
    pub fn dispose(&mut self) {
        self.engine = None;
    }
}

// ---------------------------------------------------------------------------------------------
// Library database
// ---------------------------------------------------------------------------------------------

#[napi(object)]
pub struct KeyedJson {
    pub key: String,
    pub json: String,
}

#[napi(object)]
pub struct LibraryPatchInput {
    pub replace_tracks: Option<bool>,
    pub upserts: Option<Vec<KeyedJson>>,
    pub deletes: Option<Vec<String>>,
    pub state: Option<Vec<KeyedJson>>,
}

impl From<LibraryPatchInput> for LibraryPatch {
    fn from(input: LibraryPatchInput) -> Self {
        let pairs = |values: Option<Vec<KeyedJson>>| {
            values
                .unwrap_or_default()
                .into_iter()
                .map(|value| (value.key, value.json))
                .collect()
        };
        LibraryPatch {
            replace_tracks: input.replace_tracks.unwrap_or(false),
            upserts: pairs(input.upserts),
            deletes: input.deletes.unwrap_or_default(),
            state: pairs(input.state),
        }
    }
}

type SharedDb = Arc<Mutex<Option<LibraryDb>>>;

fn with_db<T>(
    db: &SharedDb,
    run: impl FnOnce(&mut LibraryDb) -> playhead_core::Result<T>,
) -> Result<T> {
    let mut guard = db
        .lock()
        .map_err(|_| Error::new(Status::GenericFailure, "Library database lock poisoned"))?;
    let db = guard
        .as_mut()
        .ok_or_else(|| Error::new(Status::GenericFailure, "Library database is closed"))?;
    run(db).map_err(core_error)
}

pub struct LoadTask {
    db: SharedDb,
}

impl Task for LoadTask {
    type Output = String;
    type JsValue = String;

    fn compute(&mut self) -> Result<String> {
        with_db(&self.db, |db| db.load_json())
    }

    fn resolve(&mut self, _env: Env, output: String) -> Result<String> {
        Ok(output)
    }
}

pub struct ApplyTask {
    db: SharedDb,
    patch: Option<LibraryPatch>,
}

impl Task for ApplyTask {
    type Output = ();
    type JsValue = ();

    fn compute(&mut self) -> Result<()> {
        let patch = self.patch.take().unwrap_or_default();
        with_db(&self.db, |db| db.apply(&patch))
    }

    fn resolve(&mut self, _env: Env, _output: ()) -> Result<()> {
        Ok(())
    }
}

#[napi]
pub struct LibraryDatabase {
    db: SharedDb,
}

#[napi]
impl LibraryDatabase {
    #[napi(constructor)]
    pub fn new(path: String) -> Result<Self> {
        let db = LibraryDb::open(&PathBuf::from(path)).map_err(core_error)?;
        Ok(Self {
            db: Arc::new(Mutex::new(Some(db))),
        })
    }

    #[napi]
    pub fn is_initialized(&self) -> Result<bool> {
        with_db(&self.db, |db| db.is_initialized())
    }

    #[napi]
    pub fn track_count(&self) -> Result<f64> {
        with_db(&self.db, |db| db.track_count()).map(|count| count as f64)
    }

    /// Resolves to the stored `LibraryState` as JSON text.
    #[napi]
    pub fn load_json(&self) -> AsyncTask<LoadTask> {
        AsyncTask::new(LoadTask {
            db: self.db.clone(),
        })
    }

    #[napi]
    pub fn load_json_sync(&self) -> Result<String> {
        with_db(&self.db, |db| db.load_json())
    }

    /// Applies a patch in one transaction off the main thread.
    #[napi]
    pub fn apply_patch(&self, patch: LibraryPatchInput) -> AsyncTask<ApplyTask> {
        AsyncTask::new(ApplyTask {
            db: self.db.clone(),
            patch: Some(patch.into()),
        })
    }

    #[napi]
    pub fn apply_patch_sync(&self, patch: LibraryPatchInput) -> Result<()> {
        let patch: LibraryPatch = patch.into();
        with_db(&self.db, |db| db.apply(&patch))
    }

    #[napi]
    pub fn backup_to(&self, path: String) -> Result<()> {
        with_db(&self.db, |db| db.backup_to(&PathBuf::from(path)))
    }

    #[napi]
    pub fn close(&self) -> Result<()> {
        if let Ok(mut guard) = self.db.lock() {
            guard.take();
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Library scanning
// ---------------------------------------------------------------------------------------------

#[napi(object)]
pub struct FoundAudioFile {
    pub path: String,
    pub size: f64,
    pub mtime_ms: f64,
}

#[napi(object)]
pub struct FolderWalkStep {
    pub files: Vec<FoundAudioFile>,
    /// Directories fully read so far.
    pub directories: f64,
    pub done: bool,
}

/// Walks a music folder on background threads. Call `next` until `done`; `stop` (or dropping the
/// object) ends the walk early.
#[napi]
pub struct FolderWalker {
    inner: playhead_core::scan::FolderWalker,
}

#[napi]
impl FolderWalker {
    #[napi(constructor)]
    pub fn new(root: String, extensions: Vec<String>, threads: Option<u32>) -> Self {
        let threads = threads.unwrap_or(8).clamp(1, 32) as usize;
        Self {
            inner: playhead_core::scan::FolderWalker::start(
                std::path::Path::new(&root),
                extensions,
                threads,
            ),
        }
    }

    /// Files found since the last call, waiting up to `wait_ms` for the first ones. Errors are
    /// prefixed with a code: ECODEFOLDER, EPROJECTFOLDER, ECANCELLED or an errno name.
    #[napi]
    pub fn next(&mut self, max_files: u32, wait_ms: u32) -> Result<FolderWalkStep> {
        use playhead_core::scan::WalkError;
        let step = self
            .inner
            .next(
                max_files.max(1) as usize,
                std::time::Duration::from_millis(wait_ms as u64),
            )
            .map_err(|error| {
                let code = match &error {
                    WalkError::CodeFolder => "ECODEFOLDER",
                    WalkError::ProjectFolder => "EPROJECTFOLDER",
                    WalkError::Cancelled => "ECANCELLED",
                    WalkError::Io { code, .. } => code.as_str(),
                };
                let message = match &error {
                    WalkError::Io { message, path, .. } => format!("{message} ({path})"),
                    other => other.to_string(),
                };
                Error::new(Status::GenericFailure, format!("{code}: {message}"))
            })?;
        Ok(FolderWalkStep {
            files: step
                .files
                .into_iter()
                .map(|file| FoundAudioFile {
                    path: file.path,
                    size: file.size as f64,
                    mtime_ms: file.modified_ms,
                })
                .collect(),
            directories: step.directories as f64,
            done: step.done,
        })
    }

    #[napi]
    pub fn stop(&mut self) {
        self.inner.stop();
    }
}

#[napi(object)]
pub struct TrackTagsRequest {
    pub path: String,
    /// Read the embedded cover and store it in `artworkDirectory`.
    pub include_picture: bool,
}

#[napi(object)]
#[derive(Default)]
pub struct TrackTagsResult {
    pub ok: bool,
    /// For failures: an errno name when the file could not be read, "EFORMAT" when it is not a
    /// valid audio file.
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub composer: Option<String>,
    /// Every comment's text, joined with ", ".
    pub comment: Option<String>,
    pub disc: Option<String>,
    pub track_number: Option<u32>,
    pub disk_number: Option<u32>,
    pub year: Option<i64>,
    pub bpm: Option<f64>,
    pub replay_gain_track_db: Option<f64>,
    pub duration: f64,
    pub container: Option<String>,
    pub sample_rate: Option<u32>,
    pub bit_rate: Option<f64>,
    /// Where the cover was stored (`cover-<sha1>.png` in the artwork directory).
    pub artwork_path: Option<String>,
}

fn tag_pool() -> &'static rayon::ThreadPool {
    static POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();
    POOL.get_or_init(|| {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .clamp(2, 8);
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|index| format!("playhead-tags-{index}"))
            .build()
            .expect("tag reader pool")
    })
}

fn read_one(
    request: &TrackTagsRequest,
    artwork_directory: Option<&std::path::Path>,
) -> TrackTagsResult {
    use playhead_core::tags::{read_track_tags, TagReadError};
    let include_picture = request.include_picture && artwork_directory.is_some();
    match read_track_tags(std::path::Path::new(&request.path), include_picture) {
        Ok(tags) => {
            let artwork_path = match (tags.picture.as_deref(), artwork_directory) {
                (Some(bytes), Some(directory)) => {
                    playhead_core::artwork::store_cover(directory, bytes)
                        .ok()
                        .map(|path| path.to_string_lossy().into_owned())
                }
                _ => None,
            };
            TrackTagsResult {
                ok: true,
                title: tags.title,
                artist: tags.artist,
                album: tags.album,
                album_artist: tags.album_artist,
                genre: tags.genre,
                composer: tags.composer,
                comment: tags.comment,
                disc: tags.disc,
                track_number: tags.track_number,
                disk_number: tags.disk_number,
                year: tags.year,
                bpm: tags.bpm,
                replay_gain_track_db: tags.replay_gain_track_db,
                duration: tags.duration,
                container: tags.container,
                sample_rate: tags.sample_rate,
                bit_rate: tags.bit_rate,
                artwork_path,
                ..Default::default()
            }
        }
        Err(TagReadError::Io { code, message }) => TrackTagsResult {
            error_code: Some(code),
            error_message: Some(message),
            ..Default::default()
        },
        Err(TagReadError::Format(message)) => TrackTagsResult {
            error_code: Some("EFORMAT".into()),
            error_message: Some(message),
            ..Default::default()
        },
    }
}

/// Reads tags for several files in parallel and stores their covers. Blocking: call it from a
/// worker thread, in batches, so a scan can be cancelled between batches.
#[napi]
pub fn read_track_tags_batch(
    requests: Vec<TrackTagsRequest>,
    artwork_directory: Option<String>,
) -> Vec<TrackTagsResult> {
    use rayon::prelude::*;
    let directory = artwork_directory.map(PathBuf::from);
    tag_pool().install(|| {
        requests
            .par_iter()
            .map(|request| read_one(request, directory.as_deref()))
            .collect()
    })
}

/// Reads one file's tags on the thread pool, so a slow drive does not stall the caller.
#[napi]
pub fn read_track_tags(
    request: TrackTagsRequest,
    artwork_directory: Option<String>,
) -> AsyncTask<Blocking<TrackTagsResult>> {
    Blocking::task(move || {
        let directory = artwork_directory.map(PathBuf::from);
        Ok(read_one(&request, directory.as_deref()))
    })
}

#[napi(object)]
pub struct WatchFolder {
    pub id: String,
    pub path: String,
}

/// Receives the id of a folder whose contents changed. Does not keep the process alive.
type FolderChangeListener = ThreadsafeFunction<String, (), String, Status, false, true>;

/// Recursive watcher for library folders: reports each changed folder once things settle.
#[napi]
pub struct LibraryWatcher {
    inner: Option<playhead_core::watch::LibraryWatcher>,
}

#[napi]
impl LibraryWatcher {
    /// Fails when a folder cannot be watched recursively, so the caller can fall back.
    #[napi(constructor)]
    pub fn new(
        folders: Vec<WatchFolder>,
        extensions: Vec<String>,
        quiet_period_ms: u32,
        listener: FolderChangeListener,
    ) -> Result<Self> {
        let listener = Arc::new(listener);
        let folders = folders
            .into_iter()
            .map(|folder| playhead_core::watch::WatchedFolder {
                id: folder.id,
                path: PathBuf::from(folder.path),
            })
            .collect();
        let inner = playhead_core::watch::LibraryWatcher::start(
            folders,
            extensions,
            std::time::Duration::from_millis(u64::from(quiet_period_ms)),
            Arc::new(move |id| {
                listener.call(id, ThreadsafeFunctionCallMode::NonBlocking);
            }),
        )
        .map_err(|message| Error::new(Status::GenericFailure, message))?;
        Ok(Self { inner: Some(inner) })
    }

    #[napi]
    pub fn close(&mut self) {
        if let Some(mut inner) = self.inner.take() {
            inner.close();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Tag writing, artwork and caches
// ---------------------------------------------------------------------------------------------

/// Runs blocking file work on the libuv thread pool.
pub struct Blocking<T> {
    work: Option<Box<dyn FnOnce() -> Result<T> + Send>>,
}

impl<T> Blocking<T> {
    fn task(work: impl FnOnce() -> Result<T> + Send + 'static) -> AsyncTask<Self>
    where
        Self: Task,
    {
        AsyncTask::new(Blocking {
            work: Some(Box::new(work)),
        })
    }
}

impl<T: ToNapiValue + TypeName + Send + 'static> Task for Blocking<T> {
    type Output = T;
    type JsValue = T;

    fn compute(&mut self) -> Result<T> {
        let work = self.work.take().expect("a blocking task runs once");
        work()
    }

    fn resolve(&mut self, _env: Env, output: T) -> Result<T> {
        Ok(output)
    }
}

fn io_error(error: std::io::Error) -> Error {
    Error::new(
        Status::GenericFailure,
        format!("{}: {}", playhead_core::tags::io_error_code(&error), error),
    )
}

#[napi(object)]
pub struct TagPictureInput {
    pub mime_type: String,
    pub data: Buffer,
}

/// The fields to change. A missing field is left alone; an empty text or list, or zero, removes it.
#[napi(object)]
pub struct TagChangesInput {
    pub title: Option<String>,
    pub artists: Option<Vec<String>>,
    pub album: Option<String>,
    pub album_artists: Option<Vec<String>>,
    pub genres: Option<Vec<String>>,
    pub year: Option<u32>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub composers: Option<Vec<String>>,
    pub bpm: Option<u32>,
    pub comment: Option<String>,
    pub picture: Option<TagPictureInput>,
}

/// Writes the changed fields to an MP3, FLAC or WAV file's tags. Rejects with "EUNSUPPORTED: …"
/// for files it cannot safely write, or an errno code for I/O failures.
#[napi]
pub fn write_track_tags(path: String, changes: TagChangesInput) -> AsyncTask<Blocking<()>> {
    use playhead_core::tags::{Picture, TagChanges};
    let changes = TagChanges {
        title: changes.title,
        artists: changes.artists,
        album: changes.album,
        album_artists: changes.album_artists,
        genres: changes.genres,
        year: changes.year,
        track: changes.track,
        disc: changes.disc,
        composers: changes.composers,
        bpm: changes.bpm,
        comment: changes.comment,
        picture: changes.picture.map(|picture| Picture {
            mime_type: picture.mime_type,
            data: picture.data.to_vec(),
        }),
    };
    Blocking::task(move || {
        playhead_core::tags::write_track_tags(std::path::Path::new(&path), &changes).map_err(
            |error| {
                Error::new(
                    Status::GenericFailure,
                    format!("{}: {}", error.code(), error),
                )
            },
        )
    })
}

/// Stores a cover as `<key>.png` in the directory, replacing any earlier one, and returns its path.
#[napi]
pub fn write_artwork(directory: String, key: String, bytes: Buffer) -> AsyncTask<Blocking<String>> {
    let bytes = bytes.to_vec();
    Blocking::task(move || {
        let path =
            playhead_core::artwork::write_artwork(std::path::Path::new(&directory), &key, &bytes)
                .map_err(io_error)?;
        Ok(path.to_string_lossy().into_owned())
    })
}

#[napi(object)]
pub struct BpmCacheValue {
    pub bpm: f64,
    pub tempo: f64,
    pub analyzed_at: String,
}

#[napi]
pub fn read_bpm_cache(
    directory: String,
    track_id: String,
    path: String,
) -> AsyncTask<Blocking<Option<BpmCacheValue>>> {
    Blocking::task(move || {
        Ok(
            playhead_core::cache::read_bpm(std::path::Path::new(&directory), &track_id, &path).map(
                |entry| BpmCacheValue {
                    bpm: entry.bpm,
                    tempo: entry.tempo,
                    analyzed_at: entry.analyzed_at,
                },
            ),
        )
    })
}

#[napi]
pub fn write_bpm_cache(
    directory: String,
    track_id: String,
    path: String,
    entry: BpmCacheValue,
) -> AsyncTask<Blocking<()>> {
    Blocking::task(move || {
        let entry = playhead_core::cache::BpmEntry {
            bpm: entry.bpm,
            tempo: entry.tempo,
            analyzed_at: entry.analyzed_at,
        };
        playhead_core::cache::write_bpm(std::path::Path::new(&directory), &track_id, &path, &entry)
            .map_err(io_error)
    })
}

#[napi(object)]
pub struct WaveformCacheValue {
    pub duration: f64,
    pub peaks: Vec<Vec<f64>>,
}

/// The cached peaks, or null when there are none or the file changed since. Marks them as used.
#[napi]
pub fn read_waveform_cache(
    directory: String,
    track_id: String,
    path: String,
) -> AsyncTask<Blocking<Option<WaveformCacheValue>>> {
    Blocking::task(move || {
        Ok(
            playhead_core::cache::read_waveform(std::path::Path::new(&directory), &track_id, &path)
                .map(|entry| WaveformCacheValue {
                    duration: entry.duration,
                    peaks: entry.peaks,
                }),
        )
    })
}

/// Stores peaks and deletes the least recently used ones over `maxBytes` (256 MB by default).
#[napi]
pub fn write_waveform_cache(
    directory: String,
    track_id: String,
    path: String,
    duration: f64,
    peaks: Vec<Vec<f64>>,
    max_bytes: Option<f64>,
) -> AsyncTask<Blocking<()>> {
    let max_bytes = max_bytes.map_or(playhead_core::cache::WAVEFORM_MAX_BYTES, |bytes| {
        bytes.max(0.0) as u64
    });
    Blocking::task(move || {
        playhead_core::cache::write_waveform(
            std::path::Path::new(&directory),
            &track_id,
            &path,
            duration,
            &peaks,
            max_bytes,
        )
        .map_err(io_error)
    })
}

#[napi]
pub fn prune_waveform_cache(directory: String, max_bytes: Option<f64>) -> AsyncTask<Blocking<()>> {
    let max_bytes = max_bytes.map_or(playhead_core::cache::WAVEFORM_MAX_BYTES, |bytes| {
        bytes.max(0.0) as u64
    });
    Blocking::task(move || {
        playhead_core::cache::prune_waveforms(std::path::Path::new(&directory), max_bytes);
        Ok(())
    })
}

#[napi]
pub fn clear_waveform_cache(directory: String) -> AsyncTask<Blocking<()>> {
    Blocking::task(move || {
        playhead_core::cache::clear_waveforms(std::path::Path::new(&directory)).map_err(io_error)
    })
}
