import { mkdir, readFile, stat, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { Stats } from "node:fs";
import type { BpmCacheEntry, BpmCacheRequest, BpmCacheWrite } from "../../shared/library";
import { loadNativeModule } from "../native/native";
import { cacheFileName } from "./cache-file-name";

const cacheVersion = 1;
const bpmExtension = ".bpm.json";

type BpmCacheOptions = {
  directory: string;
};

type StoredBpmCacheEntry = BpmCacheEntry & {
  version: number;
  size: number;
  mtimeMs: number;
};

type CacheSourceStats = Pick<Stats, "size" | "mtimeMs">;

function cachePath(directory: string, trackId: string): string {
  return join(directory, cacheFileName(trackId, bpmExtension));
}

async function getCacheSourceStats(path: string): Promise<CacheSourceStats> {
  if (path.startsWith("soundcloud:")) return { size: 0, mtimeMs: 0 };
  return stat(path);
}

function isValidBpm(value: number): boolean {
  return Number.isFinite(value) && value > 0;
}

function isValidEntry(entry: StoredBpmCacheEntry, source: CacheSourceStats): boolean {
  return (
    entry.version === cacheVersion &&
    entry.size === source.size &&
    Math.trunc(entry.mtimeMs) === Math.trunc(source.mtimeMs) &&
    isValidBpm(entry.bpm) &&
    isValidBpm(entry.tempo) &&
    Boolean(entry.analyzedAt)
  );
}

export async function readBpmCache(
  request: BpmCacheRequest,
  options: BpmCacheOptions,
): Promise<BpmCacheEntry | null> {
  const native = loadNativeModule();
  if (native) {
    try {
      return await native.readBpmCache(options.directory, request.trackId, request.path);
    } catch {
      // Fall back to the JavaScript reader below.
    }
  }

  try {
    const [source, raw] = await Promise.all([
      getCacheSourceStats(request.path),
      readFile(cachePath(options.directory, request.trackId), "utf8"),
    ]);
    const entry = JSON.parse(raw) as StoredBpmCacheEntry;
    if (!isValidEntry(entry, source)) return null;

    return {
      bpm: entry.bpm,
      tempo: entry.tempo,
      analyzedAt: entry.analyzedAt,
    };
  } catch {
    return null;
  }
}

export async function writeBpmCache(
  write: BpmCacheWrite,
  options: BpmCacheOptions,
): Promise<void> {
  if (!isValidBpm(write.bpm) || !isValidBpm(write.tempo)) return;

  const native = loadNativeModule();
  if (native) {
    await native.writeBpmCache(options.directory, write.trackId, write.path, {
      bpm: write.bpm,
      tempo: write.tempo,
      analyzedAt: write.analyzedAt,
    });
    return;
  }

  const source = await getCacheSourceStats(write.path);
  const entry: StoredBpmCacheEntry = {
    version: cacheVersion,
    size: source.size,
    mtimeMs: source.mtimeMs,
    bpm: write.bpm,
    tempo: write.tempo,
    analyzedAt: write.analyzedAt,
  };

  await mkdir(options.directory, { recursive: true });
  await writeFile(cachePath(options.directory, write.trackId), `${JSON.stringify(entry)}\n`, "utf8");
}
