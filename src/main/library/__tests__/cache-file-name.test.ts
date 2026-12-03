import { mkdtemp, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, expect, it, vi } from "vitest";
import { readBpmCache, writeBpmCache } from "../bpm-cache";
import { cacheFileName } from "../cache-file-name";
import { readWaveformCache, writeWaveformCache } from "../waveform-cache";

// The JavaScript writers run here; the real Rust core reads what they wrote.
vi.mock("../../native/native", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../native/native")>()),
  loadNativeModule: () => null,
}));

const directories: string[] = [];

afterEach(async () => {
  await Promise.all(
    directories.splice(0).map((directory) => rm(directory, { recursive: true, force: true })),
  );
});

it("keeps short names and hashes long ones like the Rust core", () => {
  const short = "a".repeat(246);
  expect(cacheFileName(short, ".wf")).toBe(`${short}.wf`);
  expect(cacheFileName("x".repeat(300), ".wf")).toBe(
    "sha1-02fd68253071f895718c8d41f7ff665abe1a6290.wf",
  );
});

it("writes caches for track ids too long to name a file after", async () => {
  const directory = await mkdtemp(join(tmpdir(), "playhead-cache-name-"));
  directories.push(directory);
  const path = join(directory, "track.mp3");
  await writeFile(path, "audio");
  const trackId = `/Volumes/Music/${"Some Artist - Some Very Long Title ".repeat(8)}.mp3`;
  const entry = { bpm: 128, tempo: 128, analyzedAt: "2026-12-03T00:00:00.000Z" };

  await writeBpmCache({ trackId, path, ...entry }, { directory });
  await writeWaveformCache({ trackId, path, duration: 1, peaks: [[0.5]] }, { directory });
  expect(await readBpmCache({ trackId, path }, { directory })).toEqual(entry);
  expect(await readWaveformCache({ trackId, path, duration: 1 }, { directory })).not.toBeNull();
  expect((await readdir(directory)).sort()).toEqual(
    [cacheFileName(trackId, ".bpm.json"), cacheFileName(trackId, ".wf"), "track.mp3"].sort(),
  );

  const { loadNativeModule } =
    await vi.importActual<typeof import("../../native/native")>("../../native/native");
  const native = loadNativeModule();
  if (native) {
    expect(await native.readBpmCache(directory, trackId, path)).toEqual(entry);
    expect(await native.readWaveformCache(directory, trackId, path)).not.toBeNull();
  }
});
