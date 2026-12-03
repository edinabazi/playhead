import { fileResponse } from "../media/file-response";
import { PlaybackCopies } from "../media/playback-copy";
import { playbackFailure } from "../../shared/playback";
import { createReadStream } from "node:fs";
import { readFile, stat, writeFile } from "node:fs/promises";
import { join, resolve, sep } from "node:path";
import { Readable } from "node:stream";
import type {
  EditableTrackMetadata,
  LibraryFolder,
  LibraryState,
  LibraryTrack,
  PlaylistExportRequest,
  WaveformCacheRequest,
  WaveformCacheWrite,
  BpmCacheRequest,
  BpmCacheWrite,
  LibraryStatePatch,
  SelectedSource,
} from "../../shared/library";
import type {
  NativeAnalysisRequest,
  NativeAnalysisResult,
  NativeTrackQuery,
} from "../../shared/native";
import { loadNativeModule, nativeErrorCode } from "../native/native";
import { electron } from "../electron";
import { decodeArtworkPath } from "../artwork";
import { readTrackMetadata, saveTrackMetadata } from "../metadata/metadata";
import { watchLibraryFolders } from "./folder-watcher";
import { registerScanIpc } from "./scan-ipc";
import {
  countSmartPlaylistDraft,
  findLibraryDuplicates,
  getLibraryFolderTrees,
  getLibrarySummary,
  getLibraryTracksByIds,
  listLibraryAlbums,
  listLibraryArtists,
  normalizeLibraryState,
  queryLibraryTrackIds,
  queryLibraryTrackIndex,
  queryLibraryTracks,
  readLibraryShellState,
  readLibraryState,
  writeLibrarySelectedSource,
  writeLibraryPatch,
  writeLibrarySessionSettings,
  writeLibraryState,
  writeLibraryTrackAnalysis,
} from "./store";
import type { SmartPlaylistRule } from "../../shared/smart-playlist";
import { clearWaveformCache, readWaveformCache, writeWaveformCache } from "./waveform-cache";
import { readBpmCache, writeBpmCache } from "./bpm-cache";
import {
  buildPlaylistExportContent,
  getPlaylistExportDefaultPath,
  getPlaylistExportFilter,
  isSupportedPlaylistExportFormat,
  parsePlaylistImportFile,
} from "./playlist-export";
import { aiffToWav, isAiffPath } from "../media/aiff";

const { app, dialog, ipcMain, protocol, shell } = electron;

// Analysis decodes whole files on libuv's thread pool; keep some of it free for file I/O.
const maxConcurrentAnalyses = 2;
let activeAnalyses = 0;
const analysisWaiters: Array<() => void> = [];

async function withAnalysisSlot<T>(task: () => Promise<T>): Promise<T> {
  if (activeAnalyses >= maxConcurrentAnalyses) {
    await new Promise<void>((resolve) => analysisWaiters.push(resolve));
  }
  activeAnalyses += 1;
  try {
    return await task();
  } finally {
    activeAnalyses -= 1;
    analysisWaiters.shift()?.();
  }
}

/**
 * Decodes a local file once in Rust for waveform peaks, BPM, key and loudness. Resolves to null
 * when the native core is unavailable or cannot decode the format, so the renderer falls back.
 */
async function analyzeAudioNatively(
  filePath: string,
  request: NativeAnalysisRequest,
  jobId?: number,
): Promise<NativeAnalysisResult | null> {
  const native = loadNativeModule();
  if (!native) return null;
  try {
    return await withAnalysisSlot(() => native.analyzeFile(filePath, request, jobId));
  } catch (error) {
    const code = nativeErrorCode(error);
    if (code === "EUNSUPPORTED" || code === "EDECODE") return null;
    if (code === "ECANCELLED")
      throw Object.assign(new Error("Analysis aborted"), { name: "AbortError" });
    throw error;
  }
}

/**
 * Decodes an in-memory audio buffer (e.g. SoundCloud audio) once in Rust. Resolves to null when
 * the native core is unavailable or cannot decode the format.
 */
export async function analyzeAudioBytesNatively(
  bytes: ArrayBuffer | Uint8Array,
  extension: string | null | undefined,
  request: NativeAnalysisRequest,
  jobId?: number,
): Promise<NativeAnalysisResult | null> {
  const native = loadNativeModule();
  if (!native?.analyzeBytes) return null;
  const buffer = bytes instanceof Uint8Array ? Buffer.from(bytes) : Buffer.from(bytes);
  try {
    return await withAnalysisSlot(() =>
      native.analyzeBytes(buffer, extension ?? null, request, jobId),
    );
  } catch (error) {
    const code = nativeErrorCode(error);
    if (code === "EUNSUPPORTED" || code === "EDECODE") return null;
    if (code === "ECANCELLED")
      throw Object.assign(new Error("Analysis aborted"), { name: "AbortError" });
    throw error;
  }
}
function encodeMediaPath(filePath: string): string {
  return Buffer.from(filePath, "utf8").toString("base64url");
}

function decodeMediaPath(url: string): string {
  const encodedPath = new URL(url).pathname.slice(1);
  return Buffer.from(encodedPath, "base64url").toString("utf8");
}

const artworkHeaders = {
  "Access-Control-Allow-Origin": "*",
  "Cache-Control": "public, max-age=31536000, immutable",
  "Content-Type": "image/png",
};

// Content-addressed artwork tiles (`cover-<hash>.png`) are immutable, so caching them in RAM
// avoids repeated disk stat/open/stream syscalls while scrolling through large libraries.
const maxArtworkCacheBytes = 32 * 1024 * 1024;
const maxCachedArtworkFileBytes = 2 * 1024 * 1024;
const artworkCache = new Map<string, Buffer>();
let artworkCacheBytes = 0;

function getCachedArtwork(key: string): Buffer | null {
  const hit = artworkCache.get(key);
  if (!hit) return null;
  artworkCache.delete(key);
  artworkCache.set(key, hit);
  return hit;
}

function setCachedArtwork(key: string, bytes: Buffer): void {
  if (bytes.byteLength > maxCachedArtworkFileBytes) return;
  const existing = artworkCache.get(key);
  if (existing) {
    artworkCacheBytes -= existing.byteLength;
    artworkCache.delete(key);
  }
  while (artworkCacheBytes + bytes.byteLength > maxArtworkCacheBytes && artworkCache.size > 0) {
    const oldestKey = artworkCache.keys().next().value;
    if (oldestKey === undefined) break;
    const oldest = artworkCache.get(oldestKey);
    artworkCache.delete(oldestKey);
    if (oldest) artworkCacheBytes -= oldest.byteLength;
  }
  artworkCache.set(key, bytes);
  artworkCacheBytes += bytes.byteLength;
}

async function handleMediaRequest(request: Request): Promise<Response> {
  return fileResponse(decodeMediaPath(request.url), request);
}

function getArtworkDirectory(): string {
  return join(app.getPath("userData"), "artwork");
}

function isArtworkPathAllowed(filePath: string): boolean {
  const artworkDirectory = resolve(getArtworkDirectory());
  const resolvedPath = resolve(filePath);
  return resolvedPath === artworkDirectory || resolvedPath.startsWith(`${artworkDirectory}${sep}`);
}

async function handleArtworkRequest(request: Request): Promise<Response> {
  try {
    const filePath = decodeArtworkPath(request.url);
    if (!isArtworkPathAllowed(filePath)) return new Response(null, { status: 403 });

    const resolvedPath = resolve(filePath);
    const cached = getCachedArtwork(resolvedPath);
    if (cached) {
      return new Response(cached as unknown as BodyInit, {
        headers: {
          ...artworkHeaders,
          "Content-Length": String(cached.byteLength),
        },
      });
    }

    const fileInfo = await stat(resolvedPath);
    if (!fileInfo.isFile()) return new Response(null, { status: 404 });

    if (fileInfo.size <= maxCachedArtworkFileBytes) {
      const bytes = await readFile(resolvedPath);
      setCachedArtwork(resolvedPath, bytes);
      return new Response(bytes as unknown as BodyInit, {
        headers: {
          ...artworkHeaders,
          "Content-Length": String(bytes.byteLength),
        },
      });
    }

    return new Response(Readable.toWeb(createReadStream(resolvedPath)) as BodyInit, {
      headers: {
        ...artworkHeaders,
        "Content-Length": String(fileInfo.size),
      },
    });
  } catch {
    return new Response(null, { status: 404 });
  }
}

export function registerLibraryIpc(): void {
  const copies = new PlaybackCopies(app.getPath("temp"));
  const preparations = new Map<number, { id: number; controller: AbortController }>();
  ipcMain.handle("library:prepare-playback-copy", async (event, path: string, id: number) => {
    preparations.get(event.sender.id)?.controller.abort();
    const controller = new AbortController();
    preparations.set(event.sender.id, { id, controller });
    const cancel = () => controller.abort();
    event.sender.once("destroyed", cancel);
    const timeout = setTimeout(cancel, 45_000);
    try {
      const pending = copies.prepare(path, controller.signal);
      const localPath = await new Promise<string>((resolve, reject) => {
        const aborted = () =>
          reject(Object.assign(new Error("Playback preparation cancelled"), { code: "ETIMEDOUT" }));
        controller.signal.addEventListener("abort", aborted, { once: true });
        pending
          .then(resolve, reject)
          .finally(() => controller.signal.removeEventListener("abort", aborted));
      });
      return { url: `playhead-media://audio/${encodeMediaPath(localPath)}` };
    } catch (error) {
      return {
        failure: playbackFailure(controller.signal.aborted ? { code: "ETIMEDOUT" } : error),
      };
    } finally {
      clearTimeout(timeout);
      event.sender.removeListener("destroyed", cancel);
      if (preparations.get(event.sender.id)?.id === id) preparations.delete(event.sender.id);
    }
  });
  ipcMain.handle("library:cancel-playback-copy", (event, id: number) => {
    const preparation = preparations.get(event.sender.id);
    if (preparation?.id === id) preparation.controller.abort();
  });
  app.once("before-quit", () => {
    for (const preparation of preparations.values()) preparation.controller.abort();
    void copies.dispose().catch(() => {});
  });

  if (protocol.isProtocolHandled("playhead-media")) {
    protocol.unhandle("playhead-media");
  }
  protocol.handle("playhead-media", handleMediaRequest);
  if (protocol.isProtocolHandled("playhead-artwork")) {
    protocol.unhandle("playhead-artwork");
  }
  protocol.handle("playhead-artwork", handleArtworkRequest);

  ipcMain.handle("library:get-state", () => readLibraryState());
  ipcMain.handle("library:get-shell-state", () => readLibraryShellState());

  ipcMain.handle("library:save-state", async (_event, state: LibraryState) => {
    await writeLibraryState(state);
  });

  ipcMain.handle("library:save-patch", async (_event, patch: LibraryStatePatch) => {
    await writeLibraryPatch(patch);
  });

  ipcMain.handle("library:query-tracks", (_event, query: NativeTrackQuery) =>
    queryLibraryTracks(query),
  );
  ipcMain.handle("library:query-track-ids", (_event, query: NativeTrackQuery) =>
    queryLibraryTrackIds(query),
  );
  ipcMain.handle(
    "library:query-track-index",
    (_event, query: NativeTrackQuery, trackId: string) => queryLibraryTrackIndex(query, trackId),
  );
  ipcMain.handle("library:get-tracks-by-ids", (_event, ids: string[]) =>
    getLibraryTracksByIds(ids),
  );
  ipcMain.handle(
    "library:list-artists",
    (_event, search?: string, offset?: number, limit?: number) =>
      listLibraryArtists(search, offset, limit),
  );
  ipcMain.handle(
    "library:list-albums",
    (_event, search?: string, offset?: number, limit?: number) =>
      listLibraryAlbums(search, offset, limit),
  );
  ipcMain.handle("library:get-summary", () => getLibrarySummary());
  ipcMain.handle(
    "library:count-smart-playlist-draft",
    (_event, match: "all" | "any", rules: SmartPlaylistRule[], nowMs?: number) =>
      countSmartPlaylistDraft(match, rules, nowMs),
  );
  ipcMain.handle("library:get-folder-trees", () => getLibraryFolderTrees());
  ipcMain.handle("library:find-duplicates", () => findLibraryDuplicates());

  ipcMain.handle(
    "library:analyze-audio",
    (_event, filePath: string, request: NativeAnalysisRequest, jobId?: number) =>
      analyzeAudioNatively(filePath, request, jobId),
  );
  ipcMain.handle("library:cancel-audio-analysis", (_event, jobId: number) => {
    loadNativeModule()?.cancelAnalysis(jobId);
  });

  ipcMain.handle(
    "library:save-session-settings",
    async (_event, session: LibraryState["settings"]["session"]) => {
      await writeLibrarySessionSettings(session);
    },
  );

  ipcMain.handle("library:save-track-analysis", async (_event, trackId: string, bpm: number) => {
    await writeLibraryTrackAnalysis(trackId, bpm);
  });

  ipcMain.handle(
    "library:save-selected-source",
    async (_event, selectedSource: SelectedSource | null) => {
      await writeLibrarySelectedSource(selectedSource);
    },
  );

  registerScanIpc();

  ipcMain.handle(
    "library:watch-folders",
    async (_event, folders: LibraryFolder[], extensions?: string[]) => {
      await watchLibraryFolders(folders, extensions);
    },
  );

  ipcMain.handle("library:get-audio-url", (_event, filePath: string) => {
    return `playhead-media://audio/${encodeMediaPath(filePath)}`;
  });

  ipcMain.handle("library:read-audio-file", async (_event, filePath: string) => {
    const file = await readFile(filePath);
    // Web Audio cannot decode AIFF; hand the renderer the equivalent WAV instead.
    const bytes = isAiffPath(filePath) ? await aiffToWav(file) : file;
    return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
  });

  ipcMain.handle("library:get-audio-file-revision", async (_event, filePath: string) => {
    const fileInfo = await stat(filePath);
    return { size: fileInfo.size, mtimeMs: fileInfo.mtimeMs };
  });

  ipcMain.handle("library:get-waveform-cache", async (_event, request: WaveformCacheRequest) => {
    return readWaveformCache(request, {
      directory: join(app.getPath("userData"), "waveforms"),
    });
  });

  ipcMain.handle("library:save-waveform-cache", async (_event, write: WaveformCacheWrite) => {
    await writeWaveformCache(write, {
      directory: join(app.getPath("userData"), "waveforms"),
    });
  });

  ipcMain.handle("library:get-bpm-cache", async (_event, request: BpmCacheRequest) => {
    return readBpmCache(request, {
      directory: join(app.getPath("userData"), "bpm"),
    });
  });

  ipcMain.handle("library:save-bpm-cache", async (_event, write: BpmCacheWrite) => {
    await writeBpmCache(write, {
      directory: join(app.getPath("userData"), "bpm"),
    });
  });

  ipcMain.handle("library:get-track-metadata", async (_event, filePath: string) => {
    return readTrackMetadata(filePath);
  });

  ipcMain.handle(
    "library:save-track-metadata",
    async (_event, filePath: string, folderId: string, metadata: EditableTrackMetadata) => {
      return saveTrackMetadata(filePath, folderId, metadata);
    },
  );

  ipcMain.handle("library:show-item", (_event, filePath: string) => {
    shell.showItemInFolder(filePath);
  });

  ipcMain.handle("library:open-data-folder", async () => {
    await shell.openPath(app.getPath("userData"));
  });

  ipcMain.handle("library:clear-waveform-cache", async () => {
    await clearWaveformCache(join(app.getPath("userData"), "waveforms"));
  });

  ipcMain.handle("library:export-backup", async (_event, state?: LibraryState) => {
    const result = await dialog.showSaveDialog({
      title: "Export Playhead Backup",
      defaultPath: "playhead-library-backup.json",
      filters: [{ name: "JSON", extensions: ["json"] }],
    });

    if (result.canceled || !result.filePath) return false;
    // Always export the complete authoritative library from disk/SQLite so paged renderers never
    // export a partial track table.
    const fullState = (await readLibraryState()) ?? state;
    await writeFile(result.filePath, `${JSON.stringify(fullState, null, 2)}\n`, "utf8");
    return true;
  });

  ipcMain.handle("library:import-backup", async () => {
    const result = await dialog.showOpenDialog({
      title: "Import Playhead Backup",
      properties: ["openFile"],
      filters: [{ name: "JSON", extensions: ["json"] }],
    });

    if (result.canceled || !result.filePaths[0]) return null;

    const raw = await readFile(result.filePaths[0], "utf8");
    const imported = await normalizeLibraryState(JSON.parse(raw) as Partial<LibraryState>);
    return writeLibraryState(imported);
  });

  ipcMain.handle("library:export-playlist", async (_event, request: PlaylistExportRequest) => {
    if (!isSupportedPlaylistExportFormat(request.format)) {
      throw new Error("Unsupported playlist export format.");
    }

    const state = await readLibraryState();
    const playlist = state.playlists.find((item) => item.id === request.playlistId);
    if (!playlist) throw new Error("Playlist not found.");

    const tracks = playlist.trackIds
      .map((trackId) => state.tracks[trackId])
      .filter((track): track is LibraryTrack => Boolean(track));
    const exportResult = buildPlaylistExportContent(playlist, tracks, request.format);
    const skippedTrackCount =
      exportResult.skippedTrackCount + Math.max(0, playlist.trackIds.length - tracks.length);

    if (exportResult.exportedTrackCount === 0 && request.format !== "playhead") {
      throw new Error("This playlist has no local tracks to export.");
    }

    const result = await dialog.showSaveDialog({
      title: `Export ${playlist.name}`,
      defaultPath: getPlaylistExportDefaultPath(playlist.name, request.format),
      filters: [getPlaylistExportFilter(request.format)],
    });

    if (result.canceled || !result.filePath) {
      return {
        canceled: true,
        exportedTrackCount: 0,
        skippedTrackCount: 0,
      };
    }

    await writeFile(result.filePath, exportResult.content, "utf8");
    return {
      canceled: false,
      filePath: result.filePath,
      exportedTrackCount: exportResult.exportedTrackCount,
      skippedTrackCount,
    };
  });

  ipcMain.handle("library:import-playlist", async () => {
    const result = await dialog.showOpenDialog({
      title: "Import Playlist",
      properties: ["openFile"],
      filters: [
        {
          name: "DJ and Playhead playlists",
          extensions: ["m3u", "m3u8", "json", "xml", "nml", "crate"],
        },
        { name: "M3U", extensions: ["m3u", "m3u8"] },
        { name: "Playhead Playlist", extensions: ["json"] },
        { name: "rekordbox XML", extensions: ["xml"] },
        { name: "Traktor NML", extensions: ["nml"] },
        { name: "Serato Crate", extensions: ["crate"] },
      ],
    });

    if (result.canceled || !result.filePaths[0]) {
      return {
        canceled: true,
        playlists: [],
      };
    }

    const filePath = result.filePaths[0];
    const parsed = parsePlaylistImportFile(filePath, await readFile(filePath));
    return {
      canceled: false,
      filePath,
      ...parsed,
    };
  });
}
