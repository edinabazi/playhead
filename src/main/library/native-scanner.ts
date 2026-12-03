import { stat } from "node:fs/promises";
import { basename, extname } from "node:path";
import { libraryTrackMetadataVersion } from "../../shared/library";
import type {
  LibraryArtwork,
  LibraryFolder,
  LibraryState,
  LibraryTrack,
  ScannedFolder,
} from "../../shared/library";
import type { ScanProgress } from "../../shared/library-scan";
import type { NativeFoundAudioFile, NativeModule, NativeTrackTags } from "../native/native";
import { nativeErrorCode } from "../native/native";
import { audioExtensions } from "./constants";
import { cleanTitle, makeId } from "./ids";
import type { ScanOptions } from "./scanner";

// The Rust core walks the folder, reads tags on several threads and stores covers. This file
// turns its results into library tracks with the same rules as scanner.ts, which stays as the
// fallback when the native module is unavailable.

const walkBatchSize = 2_000;
const walkWaitMs = 100;
const readBatchSize = 128;
// music-metadata still returned a track with the format set for unreadable files of these
// types; for the others it failed and the track had no format.
const formatKeptOnFailure = new Set([".aac", ".mp3", ".ogg", ".opus", ".wav"]);

export type NativeScanOptions = ScanOptions & {
  native: Pick<NativeModule, "FolderWalker" | "readTrackTagsBatch">;
  artworkDirectory: string;
};

function normalizeExtensions(extensions?: string[]): string[] {
  if (!extensions || extensions.length === 0) return [...audioExtensions];
  return extensions.map((extension) => extension.toLowerCase());
}

/** Turns a native error ("ECODE: message") into what the Node scanner would have thrown. */
function scanError(error: unknown): Error {
  const message = error instanceof Error ? error.message : String(error);
  const code = nativeErrorCode(error);
  const text = code ? message.slice(code.length + 1).trim() : message;
  if (code === "ECODEFOLDER" || code === "EPROJECTFOLDER") return new Error(text);
  if (code === "ECANCELLED") return new DOMException("The scan was cancelled.", "AbortError");
  return Object.assign(new Error(text), { code: code ?? "EIO" });
}

function artworkFromPath(path: string): LibraryArtwork {
  return {
    mimeType: "image/png",
    src: `playhead-artwork://image/${Buffer.from(path, "utf8").toString("base64url")}`,
  };
}

function isUnchanged(
  existing: LibraryTrack | undefined,
  file: NativeFoundAudioFile,
): existing is LibraryTrack {
  return (
    existing?.path === file.path &&
    existing.metadataVersion === libraryTrackMetadataVersion &&
    existing.fileSize === file.size &&
    Math.trunc(existing.fileModifiedAt || 0) === Math.trunc(file.mtimeMs)
  );
}

export function trackFromTags(
  file: NativeFoundAudioFile,
  tags: NativeTrackTags,
  folderId: string,
  storedArtwork: LibraryArtwork | undefined,
  existing: LibraryTrack | undefined,
): LibraryTrack {
  const trackId = makeId(file.path);
  const fileName = basename(file.path);
  const extension = extname(file.path);

  if (!tags.ok) {
    // Keep the last known metadata when a previously imported file cannot be read.
    if (existing) return { ...existing, folderId };
    if (tags.errorCode !== "EFORMAT") {
      throw Object.assign(new Error(tags.errorMessage || "Could not read the file."), {
        code: tags.errorCode || "EIO",
      });
    }
    return {
      id: trackId,
      path: file.path,
      fileName,
      fileSize: file.size,
      fileModifiedAt: file.mtimeMs,
      title: cleanTitle(file.path),
      artist: "Unknown Artist",
      metadataVersion: libraryTrackMetadataVersion,
      duration: 0,
      ...(formatKeptOnFailure.has(extension.toLowerCase())
        ? { audioFormat: extension.slice(1).toUpperCase() }
        : {}),
      folderId,
    };
  }

  const bpm = tags.bpm ?? undefined;
  return {
    id: trackId,
    path: file.path,
    fileName,
    fileSize: file.size,
    fileModifiedAt: file.mtimeMs,
    title: tags.title || cleanTitle(file.path),
    artist: tags.artist || "Unknown Artist",
    album: tags.album ?? undefined,
    albumArtist: tags.albumArtist ?? undefined,
    genre: tags.genre ?? undefined,
    composer: tags.composer ?? undefined,
    disc: tags.disc ?? undefined,
    metadataVersion: libraryTrackMetadataVersion,
    trackNumber: tags.trackNumber || undefined,
    diskNumber: tags.diskNumber || undefined,
    year: tags.year ?? undefined,
    artwork: storedArtwork || (tags.artworkPath ? artworkFromPath(tags.artworkPath) : undefined),
    duration: tags.duration || 0,
    audioFormat: tags.container || extension.slice(1).toUpperCase(),
    sampleRate: tags.sampleRate ?? undefined,
    bitRate: tags.bitRate ?? undefined,
    bpm,
    bpmSource: bpm ? "metadata" : undefined,
    replayGainDb:
      tags.replayGainTrackDb != null && Number.isFinite(tags.replayGainTrackDb)
        ? tags.replayGainTrackDb
        : undefined,
    folderId,
  };
}

/** The native counterpart of `scanFolderPath` in scanner.ts. */
export async function scanFolderPathNatively(
  folderPath: string,
  extensions: string[] | undefined,
  existingTracks: LibraryState["tracks"],
  options: NativeScanOptions,
): Promise<ScannedFolder> {
  options.signal?.throwIfAborted();
  const folderInfo = await stat(folderPath);
  if (!folderInfo.isDirectory()) throw new Error("Selected path is not a folder.");

  const folder: LibraryFolder = {
    id: makeId(folderPath),
    name: basename(folderPath),
    path: folderPath,
    trackIds: [],
    metadataVersion: libraryTrackMetadataVersion,
  };
  const progress: ScanProgress = {
    phase: "discovering",
    discovered: 0,
    processed: 0,
    directories: 0,
  };
  let lastReport = 0;
  const report = (force = false) => {
    const now = Date.now();
    if (!force && now - lastReport < 200) return;
    lastReport = now;
    options.onProgress?.({ ...progress });
  };
  report(true);

  const files: NativeFoundAudioFile[] = [];
  const walker = new options.native.FolderWalker(folderPath, normalizeExtensions(extensions));
  try {
    for (;;) {
      if (options.signal?.aborted) walker.stop();
      options.signal?.throwIfAborted();
      let step;
      try {
        step = walker.next(walkBatchSize, walkWaitMs);
      } catch (error) {
        throw scanError(error);
      }
      for (const file of step.files) files.push(file);
      progress.discovered = files.length;
      progress.directories = step.directories;
      report();
      if (step.done) break;
      // Let progress messages and cancellation through between batches.
      await new Promise((resolve) => setImmediate(resolve));
    }
  } finally {
    walker.stop();
  }
  const collator = new Intl.Collator();
  files.sort((left, right) => collator.compare(left.path, right.path));

  progress.phase = "reading";
  report(true);
  const tracks = new Array<LibraryTrack>(files.length);
  const toRead: number[] = [];
  for (const [index, file] of files.entries()) {
    const existing = existingTracks[makeId(file.path)];
    if (isUnchanged(existing, file)) {
      tracks[index] =
        existing.folderId === folder.id ? existing : { ...existing, folderId: folder.id };
      progress.processed++;
    } else {
      toRead.push(index);
    }
  }
  report();

  for (let start = 0; start < toRead.length; start += readBatchSize) {
    options.signal?.throwIfAborted();
    const batch = toRead.slice(start, start + readBatchSize);
    const stored = await Promise.all(
      batch.map(async (index) => {
        const trackId = makeId(files[index].path);
        if (!options.artwork) return undefined;
        return (
          (await options.artwork.getAvailableArtwork(existingTracks[trackId]?.artwork)) ||
          (await options.artwork.getStoredArtwork(trackId))
        );
      }),
    );
    options.signal?.throwIfAborted();
    const results = options.native.readTrackTagsBatch(
      batch.map((index, position) => ({
        path: files[index].path,
        includePicture: !stored[position],
      })),
      options.artworkDirectory,
    );
    for (const [position, index] of batch.entries()) {
      const file = files[index];
      tracks[index] = trackFromTags(
        file,
        results[position],
        folder.id,
        stored[position],
        existingTracks[makeId(file.path)],
      );
    }
    progress.processed += batch.length;
    report();
    await new Promise((resolve) => setImmediate(resolve));
  }

  options.signal?.throwIfAborted();
  report(true);
  folder.trackIds = tracks.map((track) => track.id);
  return { folder, tracks };
}
