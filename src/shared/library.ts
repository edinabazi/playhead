import type {
  NativeAlbumPage,
  NativeAnalysisRequest,
  NativeAnalysisResult,
  NativeArtistPage,
  NativeFolderTreeNode,
  NativeLibraryShell,
  NativeLibrarySummary,
  NativePlaybackApi,
  NativeTrackPage,
  NativeTrackQuery,
} from "./native";
import type { LibraryScanProgress, LibraryScanRequest, LibraryScanResult } from "./library-scan";
import type { PlaybackCopyResult } from "./playback";
import type { TrackLyrics } from "./lyrics";
import { defaultTrackListSettings, type TrackListSettings } from "./track-list";
import type { SmartPlaylist, SmartPlaylistRule } from "./smart-playlist";

export const libraryTrackMetadataVersion = 2;

export type LibraryMode = "folder" | "library";

export type SourceType =
  | "folder"
  | "playlist"
  | "tag"
  | "loved"
  | "soundcloud"
  | "library-artists"
  | "library-artist"
  | "library-albums"
  | "library-album"
  | "library-tracks"
  | "smart-playlist";

export type TrackSource = "local" | "soundcloud";

export type SoundCloudCollectionId =
  | "playlists"
  | "liked-tracks"
  | "liked-playlists"
  | "uploads"
  | "reposted-tracks"
  | "reposted-playlists"
  | "feed";

export type SoundCloudTranscoding = {
  url: string;
  protocol?: string;
  mimeType?: string;
  preset?: string;
  quality?: string;
  snipped?: boolean;
  duration?: number;
};

export type LibraryFolder = {
  id: string;
  name: string;
  path: string;
  trackIds: string[];
  metadataVersion?: number;
};

export type LibraryTrack = {
  id: string;
  source?: TrackSource;
  path: string;
  fileName: string;
  fileSize?: number;
  fileModifiedAt?: number;
  title: string;
  artist: string;
  album?: string;
  albumArtist?: string;
  genre?: string;
  composer?: string;
  disc?: string;
  metadataVersion?: number;
  trackNumber?: number;
  diskNumber?: number;
  year?: number;
  artwork?: LibraryArtwork;
  duration: number;
  audioFormat?: string;
  sampleRate?: number;
  bitRate?: number;
  bpm?: number;
  bpmSource?: "metadata" | "analysis";
  /** ReplayGain track gain from the file's tags, in dB. */
  replayGainDb?: number;
  /** Detected key, e.g. "8A · Am". Filled in from LibraryState.trackKeys for display. */
  musicalKey?: string;
  folderId: string;
  soundcloud?: {
    id: number;
    urn?: string;
    permalinkUrl?: string;
    streamUrl?: string;
    trackAuthorization?: string;
    transcodings?: SoundCloudTranscoding[];
    streamable: boolean;
    access?: "playable" | "preview" | "blocked";
    artworkUrl?: string;
    waveformUrl?: string;
    username?: string;
  };
};

export type EditableTrackMetadata = {
  title: string;
  artist: string;
  album: string;
  albumArtist: string;
  genre: string;
  year: string;
  trackNumber: string;
  diskNumber: string;
  composer: string;
  bpm: string;
  comment: string;
  artwork?: EditableTrackArtwork;
};

export type EditableTrackArtwork = {
  mimeType: string;
  data: ArrayBuffer;
};

export type TrackMetadata = {
  editable: EditableTrackMetadata;
  format: Record<string, string>;
  common: Record<string, string>;
  native: { id: string; value: string }[];
  canSave: boolean;
  saveUnsupportedReason?: string;
};

export type LibraryArtwork = {
  mimeType: string;
  src?: string;
  dataUrl?: string;
};

export type LibraryPlaylist = {
  id: string;
  name: string;
  trackIds: string[];
  createdAt: string;
  updatedAt: string;
};

export type PlaylistExportFormat = "m3u" | "m3u8" | "playhead" | "rekordbox" | "traktor";
export type PlaylistImportFormat =
  "m3u" | "m3u8" | "playhead" | "rekordbox" | "traktor" | "serato-crate";

export type PlaylistExportRequest = {
  playlistId: string;
  format: PlaylistExportFormat;
};

export type PlaylistExportResult = {
  canceled: boolean;
  filePath?: string;
  exportedTrackCount: number;
  skippedTrackCount: number;
};

export type PlaylistImportTrack = {
  path?: string;
  title?: string;
  artist?: string;
  album?: string;
  duration?: number;
  bpm?: number;
};

export type PlaylistImportPlaylist = {
  name: string;
  tracks: PlaylistImportTrack[];
};

export type PlaylistImportResult = {
  canceled: boolean;
  filePath?: string;
  format?: PlaylistImportFormat;
  playlists: PlaylistImportPlaylist[];
};

export type LibraryTag = {
  id: string;
  name: string;
  trackIds: string[];
  createdAt: string;
  updatedAt: string;
};

export type SelectedSource = {
  type: SourceType;
  id?: string;
  path?: string;
};

export type PlaybackQueueSource = {
  path?: string;
  type: SourceType;
  id?: string;
  title?: string;
};

export type PlaybackQueueItem = {
  id: string;
  trackId: string;
};

export type PlaybackQueue = {
  items: PlaybackQueueItem[];
  shuffledItems: PlaybackQueueItem[];
  activeItemId: string | null;
  source: PlaybackQueueSource | null;
  panelOpen: boolean;
};

export type LibraryState = {
  folders: LibraryFolder[];
  tracks: Record<string, LibraryTrack>;
  playlists: LibraryPlaylist[];
  tags: LibraryTag[];
  favoriteTrackIds: string[];
  /** User markers per track id, sorted by time. Kept apart from scanned track data. */
  trackMarkers?: Record<string, TrackMarker[]>;
  smartPlaylists?: SmartPlaylist[];
  /** Detected musical keys per track id. Kept apart from scanned track data. */
  trackKeys?: Record<string, string>;
  selectedSource: SelectedSource | null;
  settings: AppSettings;
};

/**
 * Changes to `LibraryState` since the last save. Tracks are sent individually so saving a large
 * library costs the size of the edit, not the size of the library. Any other key that is present
 * replaces the stored value.
 */
export type LibraryStatePatch = {
  tracks?: { upserts: Record<string, LibraryTrack>; deletes: string[] };
} & Partial<Omit<LibraryState, "tracks">>;

export type MarkerColor =
  "yellow" | "orange" | "red" | "pink" | "purple" | "blue" | "cyan" | "green";

export type TrackMarker = {
  id: string;
  /** Position in the track, in seconds. */
  time: number;
  label: string;
  /** Palette name, so the palette can change without touching saved markers. Defaults to yellow. */
  color?: MarkerColor;
};

export type AppSettings = {
  general: GeneralSettings;
  library: LibrarySettings;
  playback: PlaybackSettings;
  appearance: AppearanceSettings;
  telemetry: TelemetrySettings;
  lastfm: LastfmSettings;
  soundcloud: SoundCloudSettings;
  discord: DiscordSettings;
  session: SessionSettings;
};

export type GeneralSettings = {
  /** Opt in to prerelease Playhead 1.0 beta builds. */
  betaUpdates: boolean;
};

export type LibrarySettings = {
  mode: LibraryMode;
  enabledAudioExtensions: string[];
  watchFolders: boolean;
  rescanOnLaunch: boolean;
  showSubfolders: boolean;
};

export type EqualizerPresetId = "flat" | "quiet" | "bass" | "vocal" | "custom";

export type QuietListeningStrength = "light" | "medium" | "strong";

export type EqualizerSettings = {
  enabled: boolean;
  preset: EqualizerPresetId;
  strength: QuietListeningStrength;
  preampDb: number;
  gainsDb: number[];
  customGainsDb: number[];
  customPreampDb: number;
};

export type PlaybackSettings = {
  seekStepSeconds: number;
  volumeStepPercent: number;
  normalizeVolume: boolean;
  rememberTrackPositions: boolean;
  restoreLastSession: boolean;
  skipUnavailableTracks: boolean;
  volumeBoostEnabled: boolean;
  equalizer: EqualizerSettings;
  /** 1 is normal speed. */
  playbackRate: number;
  /** Keep the original pitch when the speed changes. */
  preservePitch: boolean;
};

export type AppearanceSettings = {
  appTransparency: number;
  reduceMotion: boolean;
  /** Corner radius of the main window in CSS pixels. */
  windowCornerRadius: number;
};

export type TelemetrySettings = {
  enabled: boolean;
};

export type DiscordSettings = {
  /** Show the playing track as Discord activity. */
  enabled: boolean;
};

/** What Discord shows while a track plays. */
export type DiscordPresence = {
  title: string;
  artist: string;
  album?: string;
  durationSeconds: number;
  positionSeconds: number;
  /** Public artwork URL; local files fall back to the app's uploaded image. */
  artworkUrl?: string;
};

export type LastfmSettings = {
  scrobblingEnabled: boolean;
  loveSyncEnabled: boolean;
};

export type SoundCloudSettings = {
  enabled: boolean;
  visibleCollections: SoundCloudCollectionId[];
  /** Mirror hearts on SoundCloud tracks to SoundCloud likes. */
  likeSyncEnabled: boolean;
  /** When the queue ends on a SoundCloud track, keep playing similar tracks. */
  stationEnabled: boolean;
  /** Show timed comments along the waveform of SoundCloud tracks. */
  commentsEnabled: boolean;
  /** Pop up each comment as the playhead passes it. */
  commentPopupsEnabled: boolean;
};

export type SidebarGroupId = "library" | "playlists" | "tags" | "soundcloud";

export type LevelMeterSettings = {
  open: boolean;
};

export type SessionSettings = {
  activeTrackId: string | null;
  selectedTrackIds: string[];
  trackPositions: Record<string, number>;
  shuffleEnabled: boolean;
  repeatMode: "off" | "all" | "one";
  sidebarGroupOrder: SidebarGroupId[];
  expandedFolderPaths: string[];
  levelMeters: LevelMeterSettings;
  trackList: TrackListSettings;
  queue: PlaybackQueue;
};

export type ScannedFolder = {
  folder: LibraryFolder;
  tracks: LibraryTrack[];
};

export type MediaCommand = "play-pause" | "next" | "previous";

export type AppUpdateState =
  | { status: "idle"; version?: string }
  | { status: "checking"; version?: string }
  | { status: "downloading"; version?: string; progress?: number }
  | { status: "ready"; version?: string }
  | { status: "error"; version?: string; message: string };

export type LastfmState = {
  configured: boolean;
  connected: boolean;
  username?: string;
  pendingAuth: boolean;
  queueSize: number;
  lastError?: string;
};

export type SoundCloudState = {
  configured: boolean;
  connected: boolean;
  username?: string;
  pendingAuth: boolean;
  lastError?: string;
};

export type SoundCloudComment = {
  id: string;
  body: string;
  /** Position in the track, in seconds. */
  time: number;
  createdAt?: string;
  username: string;
  avatarUrl?: string;
  userUrl?: string;
};

export type SoundCloudPlaylistEdit =
  | { type: "add"; trackIds: number[] }
  | { type: "remove"; trackIds: number[] }
  | { type: "move"; trackIds: number[]; targetTrackId: number; edge: "before" | "after" };

export type SoundCloudCollection = {
  id: SoundCloudCollectionId | `playlist:${string}`;
  title: string;
  subtitle?: string;
  trackCount?: number;
  kind: "tracks" | "playlists" | "feed";
};

export type LastfmTrackPayload = {
  artist: string;
  title: string;
  album?: string;
  albumArtist?: string;
  duration?: number;
  timestamp?: number;
};

export type WaveformCacheRequest = {
  trackId: string;
  path: string;
  duration: number;
};

export type AudioFileRevision = {
  size: number;
  mtimeMs: number;
};

export type WaveformCacheEntry = {
  duration: number;
  peaks: number[][];
};

export type WaveformCacheWrite = WaveformCacheRequest & {
  peaks: number[][];
};

export type BpmCacheRequest = {
  trackId: string;
  path: string;
};

export type BpmCacheEntry = {
  bpm: number;
  tempo: number;
  analyzedAt: string;
};

export type BpmCacheWrite = BpmCacheRequest & BpmCacheEntry;

export type PlayheadApi = {
  scanLibrary: (request: LibraryScanRequest) => Promise<LibraryScanResult>;
  cancelLibraryScan: (id: string) => Promise<void>;
  onLibraryScanProgress: (callback: (progress: LibraryScanProgress) => void) => () => void;
  preparePlaybackCopy: (path: string, requestId: number) => Promise<PlaybackCopyResult>;
  cancelPlaybackCopy: (requestId: number) => Promise<void>;
  getTrackLyrics: (trackId: string) => Promise<TrackLyrics>;
  selectTrackLyrics: (trackId: string, filePath?: string | null) => Promise<TrackLyrics | null>;
  watchTrackLyrics: (trackId: string | null) => Promise<void>;
  onLyricsChanged: (callback: (trackId: string) => void) => () => void;
  getAppVersion: () => Promise<string>;
  getLibraryState: () => Promise<LibraryState>;
  getLibraryShellState?: () => Promise<NativeLibraryShell<LibraryState> | null>;
  saveLibraryState: (state: LibraryState) => Promise<void>;
  saveLibraryPatch: (patch: LibraryStatePatch) => Promise<void>;
  queryLibraryTracks?: (query: NativeTrackQuery) => Promise<NativeTrackPage<LibraryTrack> | null>;
  queryLibraryTrackIds?: (query: NativeTrackQuery) => Promise<string[] | null>;
  queryLibraryTrackIndex?: (query: NativeTrackQuery, trackId: string) => Promise<number | null>;
  getLibraryTracksByIds?: (ids: string[]) => Promise<LibraryTrack[] | null>;
  listLibraryArtists?: (
    search?: string,
    offset?: number,
    limit?: number,
  ) => Promise<NativeArtistPage | null>;
  listLibraryAlbums?: (
    search?: string,
    offset?: number,
    limit?: number,
  ) => Promise<NativeAlbumPage | null>;
  getLibrarySummary?: () => Promise<NativeLibrarySummary | null>;
  countSmartPlaylistDraft?: (
    match: "all" | "any",
    rules: SmartPlaylistRule[],
    nowMs?: number,
  ) => Promise<number | null>;
  getLibraryFolderTrees?: () => Promise<NativeFolderTreeNode[] | null>;
  findLibraryDuplicates?: () => Promise<LibraryTrack[][] | null>;
  /** Decodes a local file once in the native core. Null when the core cannot handle it. */
  analyzeAudioFile: (
    path: string,
    request: NativeAnalysisRequest,
    jobId?: number,
  ) => Promise<NativeAnalysisResult | null>;
  cancelAudioAnalysis: (jobId: number) => Promise<void>;
  /** Native playback through the Rust core, or null when it is unavailable. */
  nativePlayback: NativePlaybackApi | null;
  saveLibrarySessionSettings: (session: SessionSettings) => Promise<void>;
  saveLibraryTrackAnalysis: (trackId: string, bpm: number) => Promise<void>;
  saveLibrarySelectedSource: (selectedSource: SelectedSource | null) => Promise<void>;
  selectMusicFolder: (extensions?: string[]) => Promise<ScannedFolder[]>;
  scanFolder: (folder: LibraryFolder, extensions?: string[]) => Promise<ScannedFolder>;
  scanFolders: (folders: LibraryFolder[], extensions?: string[]) => Promise<ScannedFolder[]>;
  scanFolderPath: (path: string, extensions?: string[]) => Promise<ScannedFolder>;
  scanFolderPaths: (paths: string[], extensions?: string[]) => Promise<ScannedFolder[]>;
  getDroppedFilePath: (file: File) => string;
  getAudioFileUrl: (path: string) => Promise<string>;
  readAudioFile: (path: string) => Promise<ArrayBuffer>;
  getAudioFileRevision: (path: string) => Promise<AudioFileRevision>;
  getWaveformCache: (request: WaveformCacheRequest) => Promise<WaveformCacheEntry | null>;
  saveWaveformCache: (write: WaveformCacheWrite) => Promise<void>;
  getBpmCache: (request: BpmCacheRequest) => Promise<BpmCacheEntry | null>;
  saveBpmCache: (write: BpmCacheWrite) => Promise<void>;
  getTrackMetadata: (path: string) => Promise<TrackMetadata>;
  saveTrackMetadata: (
    path: string,
    folderId: string,
    metadata: EditableTrackMetadata,
  ) => Promise<LibraryTrack>;
  watchLibraryFolders: (folders: LibraryFolder[], extensions?: string[]) => Promise<void>;
  showItemInFolder: (path: string) => Promise<void>;
  openDataFolder: () => Promise<void>;
  clearWaveformCache: () => Promise<void>;
  exportLibraryBackup: (state: LibraryState) => Promise<boolean>;
  importLibraryBackup: () => Promise<LibraryState | null>;
  exportPlaylist: (request: PlaylistExportRequest) => Promise<PlaylistExportResult>;
  importPlaylist: () => Promise<PlaylistImportResult>;
  getUpdateState: () => Promise<AppUpdateState>;
  checkForUpdates: () => Promise<AppUpdateState>;
  installUpdate: () => Promise<boolean>;
  getLastfmState: () => Promise<LastfmState>;
  startLastfmAuth: () => Promise<LastfmState>;
  completeLastfmAuth: () => Promise<LastfmState>;
  disconnectLastfm: () => Promise<LastfmState>;
  updateLastfmNowPlaying: (track: LastfmTrackPayload) => Promise<LastfmState>;
  scrobbleLastfmTrack: (track: LastfmTrackPayload) => Promise<LastfmState>;
  loveLastfmTrack: (track: LastfmTrackPayload) => Promise<LastfmState>;
  unloveLastfmTrack: (track: LastfmTrackPayload) => Promise<LastfmState>;
  flushLastfmQueue: () => Promise<LastfmState>;
  getSoundCloudState: () => Promise<SoundCloudState>;
  startSoundCloudAuth: () => Promise<SoundCloudState>;
  completeSoundCloudAuth: (input: string) => Promise<SoundCloudState>;
  disconnectSoundCloud: () => Promise<SoundCloudState>;
  cancelSoundCloudAuth: () => Promise<SoundCloudState>;
  getSoundCloudCollections: (
    visibleCollections: SoundCloudCollectionId[],
  ) => Promise<SoundCloudCollection[]>;
  getSoundCloudCollectionTracks: (collectionId: string) => Promise<LibraryTrack[]>;
  searchSoundCloudTracks: (query: string) => Promise<LibraryTrack[]>;
  isDiscordConfigured: () => Promise<boolean>;
  setDiscordEnabled: (enabled: boolean) => Promise<void>;
  updateDiscordPresence: (presence: DiscordPresence | null) => Promise<void>;
  getSoundCloudComments: (trackId: number, trackUrn?: string) => Promise<SoundCloudComment[]>;
  postSoundCloudComment: (
    trackId: number,
    trackUrn: string | undefined,
    body: string,
    time: number,
  ) => Promise<SoundCloudComment>;
  getSoundCloudRelatedTracks: (trackId: number, trackUrn?: string) => Promise<LibraryTrack[]>;
  createSoundCloudPlaylist: (title: string, trackIds: number[]) => Promise<SoundCloudCollection>;
  renameSoundCloudPlaylist: (collectionId: string, title: string) => Promise<void>;
  deleteSoundCloudPlaylist: (collectionId: string) => Promise<void>;
  editSoundCloudPlaylist: (
    collectionId: string,
    edit: SoundCloudPlaylistEdit,
  ) => Promise<{ changed: number; tracks: LibraryTrack[] }>;
  setSoundCloudTrackLiked: (
    trackId: number,
    trackUrn: string | undefined,
    liked: boolean,
  ) => Promise<void>;
  getSoundCloudStreamUrl: (
    trackId: number,
    streamUrl?: string,
    transcodings?: SoundCloudTranscoding[],
    trackAuthorization?: string,
  ) => Promise<string>;
  getSoundCloudProgressiveStreamUrl: (
    trackId: number,
    transcodings?: SoundCloudTranscoding[],
    trackAuthorization?: string,
  ) => Promise<string | null>;
  getSoundCloudAnalysisAudioData: (
    trackId: number,
    durationSeconds: number,
    transcodings?: SoundCloudTranscoding[],
    trackAuthorization?: string,
  ) => Promise<ArrayBuffer | null>;
  analyzeSoundCloudAudio: (
    trackId: number,
    durationSeconds: number,
    transcodings: SoundCloudTranscoding[] | undefined,
    trackAuthorization: string | undefined,
    request: NativeAnalysisRequest,
    jobId?: number,
  ) => Promise<NativeAnalysisResult | null>;
  getSoundCloudImageUrl: (url: string) => Promise<string>;
  getSoundCloudWaveformPeaks: (trackId: number, url?: string) => Promise<number[][] | null>;
  onSoundCloudStateChanged: (callback: (state: SoundCloudState) => void) => () => void;
  minimizeWindow: () => Promise<void>;
  toggleMaximizeWindow: () => Promise<void>;
  closeWindow: () => Promise<void>;
  moveWindowTo: (x: number, y: number) => Promise<void>;
  setWindowBackdrop?: (options: { enabled: boolean; cornerRadius: number }) => Promise<boolean>;
  trackEvent: (eventName: string, properties?: Record<string, string | number | boolean>) => void;
  onMediaCommand: (callback: (command: MediaCommand) => void) => () => void;
  onFolderChanged: (callback: (folderId: string) => void) => () => void;
  onUpdateStateChanged: (callback: (state: AppUpdateState) => void) => () => void;
};

export const defaultLibrarySettings = (): LibrarySettings => ({
  mode: "library",
  enabledAudioExtensions: [
    ".aac",
    ".aif",
    ".aiff",
    ".flac",
    ".m4a",
    ".mp3",
    ".ogg",
    ".opus",
    ".wav",
  ],
  watchFolders: true,
  rescanOnLaunch: false,
  showSubfolders: false,
});

export const equalizerBandCount = 10;

export const defaultEqualizerSettings = (): EqualizerSettings => ({
  enabled: false,
  preset: "flat",
  strength: "medium",
  preampDb: 0,
  gainsDb: Array.from({ length: equalizerBandCount }, () => 0),
  customGainsDb: Array.from({ length: equalizerBandCount }, () => 0),
  customPreampDb: 0,
});

export const defaultPlaybackSettings = (): PlaybackSettings => ({
  seekStepSeconds: 5,
  volumeStepPercent: 5,
  normalizeVolume: false,
  rememberTrackPositions: true,
  restoreLastSession: true,
  skipUnavailableTracks: true,
  volumeBoostEnabled: false,
  equalizer: defaultEqualizerSettings(),
  playbackRate: 1,
  preservePitch: true,
});

export const defaultWindowCornerRadius = 49;
export const windowCornerRadiusOptions = [
  { label: "Large", value: defaultWindowCornerRadius },
  { label: "Medium", value: 26 },
  { label: "Small", value: 12 },
];

export const defaultAppearanceSettings = (): AppearanceSettings => ({
  appTransparency: 95,
  reduceMotion: false,
  windowCornerRadius: defaultWindowCornerRadius,
});

export const defaultTelemetrySettings = (): TelemetrySettings => ({
  enabled: true,
});

export const defaultLastfmSettings = (): LastfmSettings => ({
  scrobblingEnabled: true,
  loveSyncEnabled: false,
});

export const defaultSoundCloudSettings = (): SoundCloudSettings => ({
  enabled: true,
  visibleCollections: ["playlists"],
  likeSyncEnabled: false,
  stationEnabled: false,
  commentsEnabled: true,
  commentPopupsEnabled: true,
});

export const defaultSessionSettings = (): SessionSettings => ({
  activeTrackId: null,
  selectedTrackIds: [],
  trackPositions: {},
  shuffleEnabled: false,
  repeatMode: "off",
  sidebarGroupOrder: ["library", "playlists", "tags", "soundcloud"],
  expandedFolderPaths: [],
  levelMeters: { open: false },
  trackList: defaultTrackListSettings(),
  queue: {
    items: [],
    shuffledItems: [],
    activeItemId: null,
    source: null,
    panelOpen: false,
  },
});

export const defaultGeneralSettings = (): GeneralSettings => ({
  betaUpdates: false,
});

export const defaultAppSettings = (): AppSettings => ({
  general: defaultGeneralSettings(),
  library: defaultLibrarySettings(),
  playback: defaultPlaybackSettings(),
  appearance: defaultAppearanceSettings(),
  telemetry: defaultTelemetrySettings(),
  lastfm: defaultLastfmSettings(),
  soundcloud: defaultSoundCloudSettings(),
  discord: { enabled: false },
  session: defaultSessionSettings(),
});

export const emptyLibraryState = (): LibraryState => ({
  folders: [],
  tracks: {},
  playlists: [],
  tags: [],
  favoriteTrackIds: [],
  trackMarkers: {},
  selectedSource: null,
  settings: defaultAppSettings(),
});
