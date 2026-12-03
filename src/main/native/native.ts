import { existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type {
  NativeAlbumPage,
  NativeAnalysisRequest,
  NativeArtistPage,
  NativeDspSettings,
  NativeLibrarySummary,
  NativePlaybackStatus,
  NativeTrackPage,
  NativeTrackQuery,
} from "../../shared/native";

export type NativeKeyedJson = { key: string; json: string };
export type NativeLibraryPatch = {
  replaceTracks?: boolean;
  upserts?: NativeKeyedJson[];
  deletes?: string[];
  state?: NativeKeyedJson[];
};

export type NativeLibraryDatabase = {
  isInitialized(): boolean;
  trackCount(): number;
  loadJson(): Promise<string>;
  loadJsonSync(): string;
  loadShellJson?(): Promise<string>;
  applyPatch(patch: NativeLibraryPatch): Promise<void>;
  applyPatchSync(patch: NativeLibraryPatch): void;
  backupTo(path: string): void;
  queryTracks?(query: NativeTrackQuery): Promise<NativeTrackPage<string>>;
  queryTrackIds?(query: NativeTrackQuery): Promise<string[]>;
  queryTrackIndex?(query: NativeTrackQuery, trackId: string): Promise<number | null>;
  getTracksByIds?(ids: string[]): Promise<string[]>;
  listArtists?(search?: string | null, offset?: number, limit?: number): Promise<NativeArtistPage>;
  listAlbums?(search?: string | null, offset?: number, limit?: number): Promise<NativeAlbumPage>;
  librarySummary?(): Promise<NativeLibrarySummary>;
  countSmartPlaylistDraft?(
    matchMode: string,
    rulesJson: string,
    nowMs?: number,
  ): Promise<number>;
  getFolderTreesJson?(): Promise<string>;
  findDuplicateGroups?(): Promise<string[][]>;
  close(): void;
};

export type NativePlayer = {
  setEventListener(listener: ((event: string) => void) | null): void;
  takeEvents(): string[];
  load(path: string, token: number, position?: number, fallbackDuration?: number): void;
  play(): void;
  pause(): void;
  seek(seconds: number): void;
  setRate(rate: number, preservePitch: boolean): void;
  unload(): void;
  setDsp(settings: NativeDspSettings): void;
  status(): NativePlaybackStatus;
  dispose(): void;
};

export type NativeAnalysisOutput = {
  duration: number;
  sampleRate: number;
  channels: number;
  peaks?: Float32Array | null;
  tempo?: number | null;
  bpm?: number | null;
  key?: { tonic: number; mode: "major" | "minor"; camelot: string; name: string } | null;
  loudnessDb?: number | null;
};

export type NativeFoundAudioFile = { path: string; size: number; mtimeMs: number };
export type NativeFolderWalker = {
  next(
    maxFiles: number,
    waitMs: number,
  ): { files: NativeFoundAudioFile[]; directories: number; done: boolean };
  stop(): void;
};
export type NativeTrackTags = {
  ok: boolean;
  errorCode?: string | null;
  errorMessage?: string | null;
  title?: string | null;
  artist?: string | null;
  album?: string | null;
  albumArtist?: string | null;
  genre?: string | null;
  composer?: string | null;
  comment?: string | null;
  disc?: string | null;
  trackNumber?: number | null;
  diskNumber?: number | null;
  year?: number | null;
  bpm?: number | null;
  replayGainTrackDb?: number | null;
  duration: number;
  container?: string | null;
  sampleRate?: number | null;
  bitRate?: number | null;
  artworkPath?: string | null;
};

export type NativeLibraryWatcher = { close(): void };
export type NativeFileWatcher = { close(): void };

export type NativeSyncLyricsLine = { text: string; timestamp: number };
export type NativeSyncLyricsTag = { timeStampFormat: number; lines: NativeSyncLyricsLine[] };
export type NativeEmbeddedLyrics = {
  textLyrics: string[];
  syncLyrics: NativeSyncLyricsTag[];
};

export type NativeKeyValue = { id: string; value: string };
export type NativeInspectedMetadata = {
  tags: NativeTrackTags;
  format: NativeKeyValue[];
  common: NativeKeyValue[];
  native: NativeKeyValue[];
};

/** Fields to change. Missing ones are left alone; an empty text or list, or zero, removes one. */
export type NativeTagChanges = {
  title?: string;
  artists?: string[];
  album?: string;
  albumArtists?: string[];
  genres?: string[];
  year?: number;
  track?: number;
  disc?: number;
  composers?: string[];
  bpm?: number;
  comment?: string;
  picture?: { mimeType: string; data: Buffer };
};

export type NativeBpmCacheEntry = { bpm: number; tempo: number; analyzedAt: string };
export type NativeWaveformCacheEntry = { duration: number; peaks: number[][] };

export type NativeModule = {
  nativeVersion(): string;
  analyzeFile(
    path: string,
    options?: NativeAnalysisRequest,
    jobId?: number,
  ): Promise<NativeAnalysisOutput>;
  analyzeBytes(
    bytes: Buffer,
    extension?: string | null,
    options?: NativeAnalysisRequest,
    jobId?: number,
  ): Promise<NativeAnalysisOutput>;
  cancelAnalysis(jobId: number): void;
  NativePlayer: new () => NativePlayer;
  LibraryDatabase: new (path: string) => NativeLibraryDatabase;
  FolderWalker: new (root: string, extensions: string[], threads?: number) => NativeFolderWalker;
  readTrackTagsBatch(
    requests: { path: string; includePicture: boolean }[],
    artworkDirectory?: string | null,
  ): NativeTrackTags[];
  readTrackTags(
    request: { path: string; includePicture: boolean },
    artworkDirectory?: string | null,
  ): Promise<NativeTrackTags>;
  LibraryWatcher: new (
    folders: { id: string; path: string }[],
    extensions: string[],
    quietPeriodMs: number,
    listener: (folderId: string) => void,
  ) => NativeLibraryWatcher;
  FileWatcher?: new (
    directories: string[],
    exactPaths: string[],
    sidecarDir: string | null | undefined,
    sidecarNameLower: string | null | undefined,
    quietPeriodMs: number,
    listener: (tag: string) => void,
  ) => NativeFileWatcher;
  readEmbeddedLyrics?: (path: string) => Promise<NativeEmbeddedLyrics>;
  inspectTrackMetadata?: (path: string) => Promise<NativeInspectedMetadata>;
  writeTrackTags(path: string, changes: NativeTagChanges): Promise<void>;
  writeArtwork(directory: string, key: string, bytes: Buffer): Promise<string>;
  readBpmCache(
    directory: string,
    trackId: string,
    path: string,
  ): Promise<NativeBpmCacheEntry | null>;
  writeBpmCache(
    directory: string,
    trackId: string,
    path: string,
    entry: NativeBpmCacheEntry,
  ): Promise<void>;
  readWaveformCache(
    directory: string,
    trackId: string,
    path: string,
  ): Promise<NativeWaveformCacheEntry | null>;
  writeWaveformCache(
    directory: string,
    trackId: string,
    path: string,
    duration: number,
    peaks: number[][],
    maxBytes?: number,
  ): Promise<void>;
  pruneWaveformCache(directory: string, maxBytes?: number): Promise<void>;
  clearWaveformCache(directory: string): Promise<void>;
  setWindowBackdrop?(handle: Buffer, enabled: boolean, cornerRadius: number): boolean;
};

let loaded: NativeModule | null | undefined;
let loadedPath: string | null = null;

function candidatePaths(): string[] {
  const fileName = "playhead.node";
  const platformDir = `${process.platform}-${process.arch}`;
  const paths: string[] = [];
  if (process.env.PLAYHEAD_NATIVE_PATH) paths.push(process.env.PLAYHEAD_NATIVE_PATH);
  // Packaged app: electron-builder copies the module to resources/native.
  if (process.resourcesPath) paths.push(join(process.resourcesPath, "native", fileName));
  // Development and tests: the repository's native/build directory.
  let directory = dirname(fileURLToPath(import.meta.url));
  for (let depth = 0; depth < 5; depth += 1) {
    paths.push(join(directory, "native", "build", platformDir, fileName));
    directory = dirname(directory);
  }
  paths.push(join(process.cwd(), "native", "build", platformDir, fileName));
  return paths;
}

/**
 * Loads the Rust core, or returns null when it is missing or fails to load. Every caller keeps
 * a JavaScript fallback, so the app still works without it.
 */
export function loadNativeModule(): NativeModule | null {
  if (loaded !== undefined) return loaded;
  loaded = null;
  if (process.env.PLAYHEAD_DISABLE_NATIVE === "1") return loaded;
  for (const path of candidatePaths()) {
    if (!existsSync(path)) continue;
    try {
      const module = { exports: {} as NativeModule };
      process.dlopen(module, path);
      loaded = module.exports;
      loadedPath = path;
      return loaded;
    } catch (error) {
      console.warn("Could not load the native core; using the JavaScript fallback.", {
        path,
        error,
      });
    }
  }
  return loaded;
}

/** Where the loaded module came from, so worker threads can load the same file. */
export function loadedNativeModulePath(): string | null {
  return loadNativeModule() ? loadedPath : null;
}

/** For tests: forget the cached module so the next call honours changed environment variables. */
export function resetNativeModuleForTests(): void {
  loaded = undefined;
  loadedPath = null;
}

export function nativeErrorCode(error: unknown): string | null {
  const message = error instanceof Error ? error.message : String(error);
  const match = /^([A-Z]+):/.exec(message);
  return match ? match[1] : null;
}
