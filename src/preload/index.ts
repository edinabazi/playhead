import type { LibraryScanProgress } from "../shared/library-scan";
import type { IpcRendererEvent } from "electron";
import type {
  AppUpdateState,
  BpmCacheRequest,
  BpmCacheWrite,
  EditableTrackMetadata,
  LastfmTrackPayload,
  LibraryFolder,
  LibraryState,
  MediaCommand,
  PlayheadApi,
  SoundCloudCollectionId,
  DiscordPresence,
  SoundCloudPlaylistEdit,
  SoundCloudState,
  SoundCloudTranscoding,
  WaveformCacheRequest,
  WaveformCacheWrite,
} from "../shared/library";
import type {
  NativeDspSettings,
  NativePlaybackApi,
  NativePlaybackEvent,
  NativePlaybackStatus,
} from "../shared/native";
import { electron } from "./electron";

const { contextBridge, ipcRenderer, webUtils } = electron;

function createNativePlaybackApi(): NativePlaybackApi | null {
  let available: boolean;
  try {
    available = ipcRenderer.sendSync("native-playback:available") === true;
  } catch {
    available = false;
  }
  if (!available) return null;
  // Fire-and-forget messages keep their order and add no round trip to play/pause/seek.
  return {
    load: (url: string, token: number, position: number) =>
      ipcRenderer.send("native-playback:load", url, token, position),
    play: () => ipcRenderer.send("native-playback:play"),
    pause: () => ipcRenderer.send("native-playback:pause"),
    seek: (seconds: number) => ipcRenderer.send("native-playback:seek", seconds),
    setRate: (rate: number, preservePitch: boolean) =>
      ipcRenderer.send("native-playback:set-rate", rate, preservePitch),
    unload: () => ipcRenderer.send("native-playback:unload"),
    setDsp: (settings: NativeDspSettings) => ipcRenderer.send("native-playback:set-dsp", settings),
    onEvent: (callback: (event: NativePlaybackEvent) => void) => {
      const listener = (_event: IpcRendererEvent, payload: NativePlaybackEvent) =>
        callback(payload);
      ipcRenderer.on("native-playback:event", listener);
      return () => ipcRenderer.removeListener("native-playback:event", listener);
    },
    onStatus: (callback: (status: NativePlaybackStatus) => void) => {
      const listener = (_event: IpcRendererEvent, payload: NativePlaybackStatus) =>
        callback(payload);
      ipcRenderer.on("native-playback:status", listener);
      return () => ipcRenderer.removeListener("native-playback:status", listener);
    },
  };
}

const api: PlayheadApi = {
  scanLibrary: (request) => ipcRenderer.invoke("library:scan", request),
  cancelLibraryScan: (id) => ipcRenderer.invoke("library:cancel-scan", id),
  onLibraryScanProgress: (callback) => {
    const listener = (_event: IpcRendererEvent, progress: LibraryScanProgress) =>
      callback(progress);
    ipcRenderer.on("library:scan-progress", listener);
    return () => ipcRenderer.removeListener("library:scan-progress", listener);
  },
  preparePlaybackCopy: (path, id) => ipcRenderer.invoke("library:prepare-playback-copy", path, id),
  cancelPlaybackCopy: (id) => ipcRenderer.invoke("library:cancel-playback-copy", id),
  getTrackLyrics: (id) => ipcRenderer.invoke("lyrics:get", id),
  selectTrackLyrics: (id, path) => ipcRenderer.invoke("lyrics:select", id, path),
  watchTrackLyrics: (id) => ipcRenderer.invoke("lyrics:watch", id),
  onLyricsChanged: (callback) => {
    const listener = (_event: IpcRendererEvent, id: string) => callback(id);
    ipcRenderer.on("lyrics:changed", listener);
    return () => ipcRenderer.removeListener("lyrics:changed", listener);
  },
  getAppVersion: () => ipcRenderer.invoke("app:get-version"),
  getLibraryState: () => ipcRenderer.invoke("library:get-state"),
  getLibraryShellState: () => ipcRenderer.invoke("library:get-shell-state"),
  saveLibraryState: (state: LibraryState) => ipcRenderer.invoke("library:save-state", state),
  saveLibraryPatch: (patch) => ipcRenderer.invoke("library:save-patch", patch),
  queryLibraryTracks: (query) => ipcRenderer.invoke("library:query-tracks", query),
  queryLibraryTrackIds: (query) => ipcRenderer.invoke("library:query-track-ids", query),
  queryLibraryTrackIndex: (query, trackId) =>
    ipcRenderer.invoke("library:query-track-index", query, trackId),
  getLibraryTracksByIds: (ids) => ipcRenderer.invoke("library:get-tracks-by-ids", ids),
  listLibraryArtists: (search, offset, limit) =>
    ipcRenderer.invoke("library:list-artists", search, offset, limit),
  listLibraryAlbums: (search, offset, limit) =>
    ipcRenderer.invoke("library:list-albums", search, offset, limit),
  getLibrarySummary: () => ipcRenderer.invoke("library:get-summary"),
  countSmartPlaylistDraft: (match, rules, nowMs) =>
    ipcRenderer.invoke("library:count-smart-playlist-draft", match, rules, nowMs),
  getLibraryFolderTrees: () => ipcRenderer.invoke("library:get-folder-trees"),
  findLibraryDuplicates: () => ipcRenderer.invoke("library:find-duplicates"),
  analyzeAudioFile: (path, request, jobId) =>
    ipcRenderer.invoke("library:analyze-audio", path, request, jobId),
  cancelAudioAnalysis: (jobId) => ipcRenderer.invoke("library:cancel-audio-analysis", jobId),
  nativePlayback: createNativePlaybackApi(),
  saveLibrarySessionSettings: (session) =>
    ipcRenderer.invoke("library:save-session-settings", session),
  saveLibraryTrackAnalysis: (trackId, bpm) =>
    ipcRenderer.invoke("library:save-track-analysis", trackId, bpm),
  saveLibrarySelectedSource: (selectedSource) =>
    ipcRenderer.invoke("library:save-selected-source", selectedSource),
  selectMusicFolder: (extensions?: string[]) =>
    ipcRenderer.invoke("library:select-folder", extensions),
  scanFolder: (folder: LibraryFolder, extensions?: string[]) =>
    ipcRenderer.invoke("library:scan-folder", folder, extensions),
  scanFolders: (folders: LibraryFolder[], extensions?: string[]) =>
    ipcRenderer.invoke("library:scan-folders", folders, extensions),
  scanFolderPath: (path: string, extensions?: string[]) =>
    ipcRenderer.invoke("library:scan-folder-path", path, extensions),
  scanFolderPaths: (paths: string[], extensions?: string[]) =>
    ipcRenderer.invoke("library:scan-folder-paths", paths, extensions),
  getDroppedFilePath: (file: File) => webUtils.getPathForFile(file),
  getAudioFileUrl: (path: string) => ipcRenderer.invoke("library:get-audio-url", path),
  readAudioFile: (path: string) => ipcRenderer.invoke("library:read-audio-file", path),
  getAudioFileRevision: (path: string) =>
    ipcRenderer.invoke("library:get-audio-file-revision", path),
  getWaveformCache: (request: WaveformCacheRequest) =>
    ipcRenderer.invoke("library:get-waveform-cache", request),
  saveWaveformCache: (write: WaveformCacheWrite) =>
    ipcRenderer.invoke("library:save-waveform-cache", write),
  getBpmCache: (request: BpmCacheRequest) => ipcRenderer.invoke("library:get-bpm-cache", request),
  saveBpmCache: (write: BpmCacheWrite) => ipcRenderer.invoke("library:save-bpm-cache", write),
  getTrackMetadata: (path: string) => ipcRenderer.invoke("library:get-track-metadata", path),
  saveTrackMetadata: (path: string, folderId: string, metadata: EditableTrackMetadata) =>
    ipcRenderer.invoke("library:save-track-metadata", path, folderId, metadata),
  watchLibraryFolders: (folders: LibraryFolder[], extensions?: string[]) =>
    ipcRenderer.invoke("library:watch-folders", folders, extensions),
  showItemInFolder: (path: string) => ipcRenderer.invoke("library:show-item", path),
  openDataFolder: () => ipcRenderer.invoke("library:open-data-folder"),
  clearWaveformCache: () => ipcRenderer.invoke("library:clear-waveform-cache"),
  exportLibraryBackup: (state: LibraryState) => ipcRenderer.invoke("library:export-backup", state),
  importLibraryBackup: () => ipcRenderer.invoke("library:import-backup"),
  exportPlaylist: (request) => ipcRenderer.invoke("library:export-playlist", request),
  importPlaylist: () => ipcRenderer.invoke("library:import-playlist"),
  getUpdateState: () => ipcRenderer.invoke("app-updates:get-state"),
  checkForUpdates: () => ipcRenderer.invoke("app-updates:check"),
  installUpdate: () => ipcRenderer.invoke("app-updates:install"),
  getLastfmState: () => ipcRenderer.invoke("lastfm:get-state"),
  startLastfmAuth: () => ipcRenderer.invoke("lastfm:start-auth"),
  completeLastfmAuth: () => ipcRenderer.invoke("lastfm:complete-auth"),
  disconnectLastfm: () => ipcRenderer.invoke("lastfm:disconnect"),
  updateLastfmNowPlaying: (track: LastfmTrackPayload) =>
    ipcRenderer.invoke("lastfm:update-now-playing", track),
  scrobbleLastfmTrack: (track: LastfmTrackPayload) => ipcRenderer.invoke("lastfm:scrobble", track),
  loveLastfmTrack: (track: LastfmTrackPayload) => ipcRenderer.invoke("lastfm:love", track),
  unloveLastfmTrack: (track: LastfmTrackPayload) => ipcRenderer.invoke("lastfm:unlove", track),
  flushLastfmQueue: () => ipcRenderer.invoke("lastfm:flush-queue"),
  getSoundCloudState: () => ipcRenderer.invoke("soundcloud:get-state"),
  startSoundCloudAuth: () => ipcRenderer.invoke("soundcloud:start-auth"),
  completeSoundCloudAuth: (input: string) => {
    let code = input.trim();
    let state: string | undefined;
    try {
      const url = new URL(code);
      code = url.searchParams.get("code") || code;
      state = url.searchParams.get("state") || undefined;
    } catch {
      // Plain authorization codes are accepted.
    }
    return ipcRenderer.invoke("soundcloud:complete-auth", code, state);
  },
  disconnectSoundCloud: () => ipcRenderer.invoke("soundcloud:disconnect"),
  cancelSoundCloudAuth: () => ipcRenderer.invoke("soundcloud:cancel-auth"),
  getSoundCloudCollections: (visibleCollections: SoundCloudCollectionId[]) =>
    ipcRenderer.invoke("soundcloud:get-collections", visibleCollections),
  getSoundCloudCollectionTracks: (collectionId: string) =>
    ipcRenderer.invoke("soundcloud:get-collection-tracks", collectionId),
  searchSoundCloudTracks: (query: string) => ipcRenderer.invoke("soundcloud:search-tracks", query),
  isDiscordConfigured: () => ipcRenderer.invoke("discord:is-configured"),
  setDiscordEnabled: (enabled: boolean) => ipcRenderer.invoke("discord:set-enabled", enabled),
  updateDiscordPresence: (presence: DiscordPresence | null) =>
    ipcRenderer.invoke("discord:update", presence),
  getSoundCloudComments: (trackId: number, trackUrn?: string) =>
    ipcRenderer.invoke("soundcloud:get-comments", trackId, trackUrn),
  postSoundCloudComment: (
    trackId: number,
    trackUrn: string | undefined,
    body: string,
    time: number,
  ) => ipcRenderer.invoke("soundcloud:post-comment", trackId, trackUrn, body, time),
  getSoundCloudRelatedTracks: (trackId: number, trackUrn?: string) =>
    ipcRenderer.invoke("soundcloud:get-related-tracks", trackId, trackUrn),
  createSoundCloudPlaylist: (title: string, trackIds: number[]) =>
    ipcRenderer.invoke("soundcloud:create-playlist", title, trackIds),
  renameSoundCloudPlaylist: (collectionId: string, title: string) =>
    ipcRenderer.invoke("soundcloud:rename-playlist", collectionId, title),
  deleteSoundCloudPlaylist: (collectionId: string) =>
    ipcRenderer.invoke("soundcloud:delete-playlist", collectionId),
  editSoundCloudPlaylist: (collectionId: string, edit: SoundCloudPlaylistEdit) =>
    ipcRenderer.invoke("soundcloud:edit-playlist", collectionId, edit),
  setSoundCloudTrackLiked: (trackId: number, trackUrn: string | undefined, liked: boolean) =>
    ipcRenderer.invoke("soundcloud:set-track-liked", trackId, trackUrn, liked),
  getSoundCloudStreamUrl: (
    trackId: number,
    streamUrl?: string,
    transcodings?: SoundCloudTranscoding[],
    trackAuthorization?: string,
  ) =>
    ipcRenderer.invoke(
      "soundcloud:get-stream-url",
      trackId,
      streamUrl,
      transcodings,
      trackAuthorization,
    ),
  getSoundCloudProgressiveStreamUrl: (
    trackId: number,
    transcodings?: SoundCloudTranscoding[],
    trackAuthorization?: string,
  ) =>
    ipcRenderer.invoke(
      "soundcloud:get-progressive-stream-url",
      trackId,
      transcodings,
      trackAuthorization,
    ),
  getSoundCloudAnalysisAudioData: (
    trackId: number,
    durationSeconds: number,
    transcodings?: SoundCloudTranscoding[],
    trackAuthorization?: string,
  ) =>
    ipcRenderer.invoke(
      "soundcloud:get-analysis-audio-data",
      trackId,
      durationSeconds,
      transcodings,
      trackAuthorization,
    ),
  analyzeSoundCloudAudio: (
    trackId,
    durationSeconds,
    transcodings,
    trackAuthorization,
    request,
    jobId,
  ) =>
    ipcRenderer.invoke(
      "soundcloud:analyze-audio",
      trackId,
      durationSeconds,
      transcodings,
      trackAuthorization,
      request,
      jobId,
    ),
  getSoundCloudImageUrl: (url: string) => ipcRenderer.invoke("soundcloud:get-image-url", url),
  getSoundCloudWaveformPeaks: (trackId: number, url?: string) =>
    ipcRenderer.invoke("soundcloud:get-waveform-peaks", trackId, url),
  onSoundCloudStateChanged: (callback: (state: SoundCloudState) => void) => {
    const listener = (_event: IpcRendererEvent, state: SoundCloudState) => callback(state);
    ipcRenderer.on("soundcloud:state-changed", listener);
    return () => ipcRenderer.removeListener("soundcloud:state-changed", listener);
  },
  minimizeWindow: () => ipcRenderer.invoke("window:minimize"),
  toggleMaximizeWindow: () => ipcRenderer.invoke("window:toggle-maximize"),
  closeWindow: () => ipcRenderer.invoke("window:close"),
  moveWindowTo: (x: number, y: number) => ipcRenderer.invoke("window:move-to", x, y),
  setWindowBackdrop: (options: { enabled: boolean; cornerRadius: number }) =>
    ipcRenderer.invoke("window:set-backdrop", options),
  trackEvent: (eventName: string, properties?: Record<string, string | number | boolean>) => {
    void ipcRenderer.invoke("telemetry:track", eventName, properties);
  },
  onMediaCommand: (callback: (command: MediaCommand) => void) => {
    const listener = (_event: IpcRendererEvent, command: MediaCommand) => callback(command);
    ipcRenderer.on("media-command", listener);
    return () => ipcRenderer.removeListener("media-command", listener);
  },
  onFolderChanged: (callback: (folderId: string) => void) => {
    const listener = (_event: IpcRendererEvent, folderId: string) => callback(folderId);
    ipcRenderer.on("library:folder-changed", listener);
    return () => ipcRenderer.removeListener("library:folder-changed", listener);
  },
  onUpdateStateChanged: (callback: (state: AppUpdateState) => void) => {
    const listener = (_event: IpcRendererEvent, state: AppUpdateState) => callback(state);
    ipcRenderer.on("app-updates:state-changed", listener);
    return () => ipcRenderer.removeListener("app-updates:state-changed", listener);
  },
};

contextBridge.exposeInMainWorld("playhead", api);
