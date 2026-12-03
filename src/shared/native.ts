// Types shared by the main process, preload and renderer for the Rust core (native/).

export type NativeAnalysisRequest = {
  peaks?: boolean;
  bpm?: boolean;
  key?: boolean;
  loudness?: boolean;
  /** Library duration, used when the container does not state one. */
  fallbackDuration?: number;
};

export type NativeAnalysisResult = {
  duration: number;
  sampleRate: number;
  channels: number;
  /** One normalised peak per waveform bucket (20 per second, at most 24 000). */
  peaks?: Float32Array | null;
  tempo?: number | null;
  bpm?: number | null;
  key?: { tonic: number; mode: "major" | "minor"; camelot: string; name: string } | null;
  loudnessDb?: number | null;
};

export type NativeDspSettings = {
  processingEnabled: boolean;
  preampDb: number;
  gainsDb: number[];
  boostGain: number;
  volume: number;
  muted: boolean;
};

export type NativePlaybackStatus = {
  token: number;
  playing: boolean;
  position: number;
  duration: number;
  advancing: number;
  buffering: boolean;
  ended: boolean;
  peakLeft: number;
  peakRight: number;
  limiterReductionDb: number;
  sampleRate: number;
};

export type NativePlaybackEvent =
  | { type: "loaded"; token: number; duration: number; sampleRate: number; channels: number }
  | { type: "loadFailed"; token: number; code: string; message: string }
  | { type: "seeked"; token: number; position: number }
  | { type: "durationChange"; token: number; duration: number }
  | { type: "ended"; token: number; position: number }
  | { type: "error"; token: number; code: string; message: string }
  | { type: "output"; device: string; sampleRate: number; channels: number }
  | { type: "outputFailed"; message: string };

export type NativePlaybackApi = {
  /** `url` is a playhead-media:// URL for a local file. */
  load: (url: string, token: number, position: number) => void;
  play: () => void;
  pause: () => void;
  seek: (seconds: number) => void;
  setRate: (rate: number, preservePitch: boolean) => void;
  unload: () => void;
  setDsp: (settings: NativeDspSettings) => void;
  onEvent: (callback: (event: NativePlaybackEvent) => void) => () => void;
  onStatus: (callback: (status: NativePlaybackStatus) => void) => () => void;
};

export type NativeTrackQuery = {
  sourceType:
    | "library-tracks"
    | "library-artist"
    | "library-album"
    | "loved"
    | "tag"
    | "folder"
    | "playlist"
    | "smart-playlist";
  sourceId?: string;
  subfolderPath?: string;
  includeSubfolders?: boolean;
  search?: string;
  sortColumn?: string;
  sortDirection?: "asc" | "desc";
  offset?: number;
  limit?: number;
  skipCount?: boolean;
  nowMs?: number;
};

export type NativeTrackPage<T = unknown> = {
  total: number;
  totalDuration: number;
  tracks: T[];
};

export type NativeArtistSummary = {
  id: string;
  name: string;
  trackCount: number;
  artworkSrc?: string | null;
  artworkSrcs?: string[];
};

export type NativeArtistPage = {
  total: number;
  items: NativeArtistSummary[];
};

export type NativeAlbumSummary = {
  id: string;
  title: string;
  artist: string;
  year?: number | null;
  trackCount: number;
  artworkSrc?: string | null;
};

export type NativeAlbumPage = {
  total: number;
  items: NativeAlbumSummary[];
};

export type NativeLibrarySummary = {
  trackCount: number;
  artistCount: number;
  albumCount: number;
  favoriteCount: number;
  totalDuration: number;
};

export type NativeFolderTreeNode = {
  path: string;
  name: string;
  trackCount: number;
  directTrackCount: number;
  children: NativeFolderTreeNode[];
};

export type NativeLibraryShell<TState = unknown> = {
  state: TState;
  summary: NativeLibrarySummary;
  folderTrees: NativeFolderTreeNode[];
};
