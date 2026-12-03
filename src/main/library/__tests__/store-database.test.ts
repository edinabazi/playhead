import { existsSync } from "node:fs";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { emptyLibraryState, type LibraryState, type LibraryTrack } from "../../../shared/library";
import { loadNativeModule } from "../../native/native";

const storeTestState = vi.hoisted(() => ({ userDataDir: "" }));

vi.mock("../../electron", () => ({
  electron: { app: { getPath: () => storeTestState.userDataDir } },
}));

import {
  readLibraryState,
  resetLibraryStoreCache,
  writeLibraryPatch,
  writeLibraryState,
  writeLibraryTrackAnalysis,
} from "../store";

function track(id: string, extra: Partial<LibraryTrack> = {}): LibraryTrack {
  return {
    id,
    path: `/music/${id}.mp3`,
    fileName: `${id}.mp3`,
    title: id.toUpperCase(),
    artist: "Artist",
    duration: 180,
    folderId: "folder-1",
    ...extra,
  };
}

function stateWith(tracks: LibraryTrack[]): LibraryState {
  return {
    ...emptyLibraryState(),
    tracks: Object.fromEntries(tracks.map((entry) => [entry.id, entry])),
  };
}

async function restart(): Promise<LibraryState> {
  resetLibraryStoreCache();
  return readLibraryState();
}

// Needs the native core (npm run native:build). Without it the app uses library.json instead,
// which store.test.ts covers.
describe.skipIf(!loadNativeModule())("library database store", () => {
  beforeEach(async () => {
    resetLibraryStoreCache();
    storeTestState.userDataDir = await mkdtemp(join(tmpdir(), "playhead-db-"));
  });

  afterEach(async () => {
    resetLibraryStoreCache();
    await rm(storeTestState.userDataDir, { recursive: true, force: true });
  });

  it("migrates library.json once and keeps reading from the database", async () => {
    const legacy = stateWith([track("a"), track("b")]);
    await writeFile(join(storeTestState.userDataDir, "library.json"), JSON.stringify(legacy));

    const migrated = await readLibraryState();
    expect(Object.keys(migrated.tracks)).toEqual(["a", "b"]);
    expect(existsSync(join(storeTestState.userDataDir, "library.sqlite"))).toBe(true);

    // Later edits to library.json are ignored: the database is the store now.
    await writeFile(
      join(storeTestState.userDataDir, "library.json"),
      JSON.stringify(stateWith([track("z")])),
    );
    const restored = await restart();
    expect(Object.keys(restored.tracks)).toEqual(["a", "b"]);
  });

  it("applies patches to tracks and other keys", async () => {
    await writeLibraryState(stateWith([track("a"), track("b"), track("c")]));

    await writeLibraryPatch({
      tracks: { upserts: { b: track("b", { title: "Renamed" }), d: track("d") }, deletes: ["a"] },
      favoriteTrackIds: ["d"],
    });

    const restored = await restart();
    expect(Object.keys(restored.tracks).sort()).toEqual(["b", "c", "d"]);
    expect(restored.tracks.b.title).toBe("Renamed");
    expect(restored.favoriteTrackIds).toEqual(["d"]);
    expect(restored.playlists).toEqual([]);
  });

  it("keeps an analysed BPM when a patch sends the track without one", async () => {
    await writeLibraryState(stateWith([track("a")]));
    await writeLibraryTrackAnalysis("a", 124);

    await writeLibraryPatch({
      tracks: { upserts: { a: track("a", { title: "Edited" }) }, deletes: [] },
    });

    const restored = await restart();
    expect(restored.tracks.a.title).toBe("Edited");
    expect(restored.tracks.a.bpm).toBe(124);
    expect(restored.tracks.a.bpmSource).toBe("analysis");
    expect(existsSync(join(storeTestState.userDataDir, "track-analysis.jsonl"))).toBe(false);
  });

  it("replaces every track on a full save", async () => {
    await writeLibraryState(stateWith([track("a"), track("b")]));
    await writeLibraryState(stateWith([track("c")]));

    const restored = await restart();
    expect(Object.keys(restored.tracks)).toEqual(["c"]);
  });

  it("saves selected source and settings with patches", async () => {
    await writeLibraryState(stateWith([track("a")]));
    const settings = emptyLibraryState().settings;
    await writeLibraryPatch({
      selectedSource: { type: "playlist", id: "p1" },
      settings: { ...settings, playback: { ...settings.playback, playbackRate: 1.25 } },
    });

    const restored = await restart();
    expect(restored.selectedSource).toEqual({ type: "playlist", id: "p1" });
    expect(restored.settings.playback.playbackRate).toBe(1.25);
  });
});
