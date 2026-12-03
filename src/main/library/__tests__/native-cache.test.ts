import { mkdtemp, readdir, readFile, rm, stat, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { afterEach, describe, expect, it } from "vitest";
import { loadNativeModule } from "../../native/native";
import { cacheFileName } from "../cache-file-name";
import {
  decodeWaveformCache,
  encodeWaveformCache,
  getWaveformCachePeakCount,
  waveformCacheChannels,
  waveformCacheMaxPeaks,
  waveformCachePeakRate,
} from "../waveform-cache";

// Caches written by earlier versions must stay valid, so the Rust core has to write the same
// bytes the JavaScript code did.
const native = loadNativeModule();
const directories: string[] = [];

async function setup() {
  const directory = await mkdtemp(join(tmpdir(), "playhead-native-cache-"));
  directories.push(directory);
  const source = join(directory, "track.mp3");
  await writeFile(source, Buffer.from("audio-source"));
  return { directory, source, info: await stat(source) };
}

afterEach(async () => {
  await Promise.all(
    directories.splice(0).map((directory) => rm(directory, { recursive: true, force: true })),
  );
});

describe.skipIf(!native)("native caches", () => {
  it("writes waveform files byte for byte like the JavaScript encoder", async () => {
    const { directory, source, info } = await setup();
    const duration = 3.37;
    const peaks = [
      Array.from({ length: 80 }, (_, index) => Math.sin(index * 0.7) * 1.2 + (index % 7) / 254),
    ];
    peaks[0][3] = Number.NaN;
    peaks[0][4] = 0.5;
    peaks[0][5] = -0.5;
    await native!.writeWaveformCache(directory, "a/b ü", source, duration, peaks);

    const written = await readFile(join(directory, `${encodeURIComponent("a/b ü")}.wf`));
    const expected = encodeWaveformCache(
      {
        version: 1,
        size: info.size,
        mtimeMs: info.mtimeMs,
        duration,
        channels: waveformCacheChannels,
        peakRate: waveformCachePeakRate,
        maxPeaks: waveformCacheMaxPeaks,
        peakCount: getWaveformCachePeakCount(duration),
      },
      peaks,
    );
    expect(written.equals(expected)).toBe(true);
    expect(await native!.readWaveformCache(directory, "a/b ü", source)).toEqual(
      decodeWaveformCache(expected)?.entry,
    );
  });

  it("writes BPM files like JSON.stringify", async () => {
    const { directory, source, info } = await setup();
    const entry = { bpm: 174, tempo: 173.98765, analyzedAt: '2026-12-03T00:00:00.000Z "x"' };
    await native!.writeBpmCache(directory, "id:1", source, entry);
    const written = await readFile(
      join(directory, `${encodeURIComponent("id:1")}.bpm.json`),
      "utf8",
    );
    expect(written).toBe(
      `${JSON.stringify({ version: 1, size: info.size, mtimeMs: info.mtimeMs, ...entry })}\n`,
    );
    expect(await native!.readBpmCache(directory, "id:1", source)).toEqual(entry);
  });

  it("writes cache files whose names are close to the 255-byte limit", async () => {
    const { directory, source } = await setup();
    const trackId = "a".repeat(244);
    await native!.writeBpmCache(directory, trackId, source, {
      bpm: 120,
      tempo: 120,
      analyzedAt: "2026-12-03T00:00:00.000Z",
    });
    await native!.writeWaveformCache(directory, trackId, source, 1, [[0.5]]);
    await native!.writeArtwork(directory, "b".repeat(251), Buffer.from("not an image"));
    expect(await native!.readBpmCache(directory, trackId, source)).not.toBeNull();
    expect(await native!.readWaveformCache(directory, trackId, source)).not.toBeNull();
  });

  it("writes caches for track ids too long to name a file after", async () => {
    const { directory, source } = await setup();
    const trackId = `/Volumes/Music/${"Some Artist - Some Very Long Title ".repeat(8)}.mp3`;
    const entry = { bpm: 128, tempo: 128, analyzedAt: "2026-12-03T00:00:00.000Z" };
    await native!.writeBpmCache(directory, trackId, source, entry);
    await native!.writeWaveformCache(directory, trackId, source, 1, [[0.5]]);
    expect(await native!.readBpmCache(directory, trackId, source)).toEqual(entry);
    expect(await native!.readWaveformCache(directory, trackId, source)).not.toBeNull();
    const files = await readdir(directory);
    expect(files).toContain(cacheFileName(trackId, ".bpm.json"));
    expect(files).toContain(cacheFileName(trackId, ".wf"));
  });
});
