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
  countSmartPlaylistDraft,
  findLibraryDuplicates,
  getLibraryFolderTrees,
  getLibrarySummary,
  getLibraryTracksByIds,
  listLibraryAlbums,
  listLibraryArtists,
  queryLibraryTrackIds,
  queryLibraryTrackIndex,
  queryLibraryTracks,
  readLibraryShellState,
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

  it("queries paged tracks, smart playlists, search, sorting, artists, albums, and summary via SQLite", async () => {
    const state: LibraryState = {
      ...emptyLibraryState(),
      folders: [
        { id: "f1", name: "Music", path: "/music", trackIds: ["t3", "t1", "t2"] },
      ],
      playlists: [
        {
          id: "pl1",
          name: "Warmup",
          trackIds: ["t2", "t1"],
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-01T00:00:00Z",
        },
      ],
      tags: [
        {
          id: "tag1",
          name: "Club",
          trackIds: ["t1", "t3"],
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-01T00:00:00Z",
        },
      ],
      favoriteTrackIds: ["t3", "t1"],
      trackKeys: { t1: "8A · Am", t2: "10B · D" },
      smartPlaylists: [
        {
          id: "sp1",
          name: "Club Techno",
          match: "all",
          rules: [
            { id: "r1", field: "genre", operator: "contains", value: "techno" },
            { id: "r2", field: "bpm", operator: "greaterThan", value: "125" },
            { id: "r3", field: "tag", operator: "is", value: "tag1" },
          ],
          createdAt: "2026-01-01T00:00:00Z",
          updatedAt: "2026-01-01T00:00:00Z",
        },
      ],
      tracks: {
        t1: track("t1", {
          folderId: "f1",
          path: "/music/sub/alpha.flac",
          fileName: "alpha.flac",
          title: "Alpha",
          artist: "DJ Nova",
          album: "Night",
          genre: "Deep Techno",
          bpm: 132,
          year: 2025,
          trackNumber: 2,
          diskNumber: 1,
          duration: 300,
          audioFormat: "FLAC",
        }),
        t2: track("t2", {
          folderId: "f1",
          path: "/music/beta.mp3",
          fileName: "beta.mp3",
          title: "Beta",
          artist: "DJ Nova",
          album: "Night",
          genre: "House",
          bpm: 122,
          year: 2023,
          trackNumber: 1,
          diskNumber: 1,
          duration: 240,
          audioFormat: "MPEG",
        }),
        t3: track("t3", {
          folderId: "f1",
          path: "/music/gamma.opus",
          fileName: "gamma.opus",
          title: "Gamma",
          artist: "Sol",
          album: "Dawn",
          genre: "Techno",
          duration: 180,
          audioFormat: "Ogg",
        }),
      },
    };
    await writeLibraryState(state);

    const summary = await getLibrarySummary();
    expect(summary).toEqual({
      trackCount: 3,
      artistCount: 2,
      albumCount: 2,
      favoriteCount: 2,
      totalDuration: 720,
    });

    const page = await queryLibraryTracks({
      sourceType: "library-tracks",
      sortColumn: "bpm",
      sortDirection: "desc",
      offset: 0,
      limit: 2,
    });
    expect(page?.total).toBe(3);
    expect(page?.totalDuration).toBe(720);
    expect(page?.tracks.map((t) => t.id)).toEqual(["t1", "t2"]);

    // Missing BPM stays at end in ascending order too.
    const bpmAscIds = await queryLibraryTrackIds({
      sourceType: "library-tracks",
      sortColumn: "bpm",
      sortDirection: "asc",
    });
    expect(bpmAscIds).toEqual(["t2", "t1", "t3"]);

    // Key column sort via track_keys index table (missing key t3 sorts last).
    const keyDescIds = await queryLibraryTrackIds({
      sourceType: "library-tracks",
      sortColumn: "key",
      sortDirection: "desc",
    });
    expect(keyDescIds).toEqual(["t1", "t2", "t3"]);

    // Album default order sorts by diskNumber, trackNumber, title.
    const albumIds = await queryLibraryTrackIds({
      sourceType: "library-album",
      sourceId: "dj nova::night",
    });
    expect(albumIds).toEqual(["t2", "t1"]);

    // Smart playlist + playlist order + subfolder filter + search.
    expect(
      await queryLibraryTrackIds({ sourceType: "smart-playlist", sourceId: "sp1" }),
    ).toEqual(["t1"]);
    expect(
      await queryLibraryTrackIds({ sourceType: "playlist", sourceId: "pl1" }),
    ).toEqual(["t2", "t1"]);
    expect(
      await queryLibraryTrackIds({
        sourceType: "folder",
        sourceId: "f1",
        subfolderPath: "/music",
        includeSubfolders: false,
      }),
    ).toEqual(["t3", "t2"]);
    expect(
      await queryLibraryTrackIds({
        sourceType: "library-tracks",
        search: "nova deep",
      }),
    ).toEqual(["t1"]);

    const artists = await listLibraryArtists(undefined, 0, 10);
    expect(artists?.total).toBe(2);
    expect(artists?.items.map((a) => [a.name, a.trackCount])).toEqual([
      ["DJ Nova", 2],
      ["Sol", 1],
    ]);

    const albums = await listLibraryAlbums("night", 0, 10);
    expect(albums?.total).toBe(1);
    expect(albums?.items[0]).toMatchObject({ title: "Night", artist: "DJ Nova", trackCount: 2 });

    const fetched = await getLibraryTracksByIds(["t3", "t1"]);
    expect(fetched?.map((t) => t.id)).toEqual(["t3", "t1"]);

    // Shell state loads metadata + summary + folder trees + ONLY active/queued tracks.
    resetLibraryStoreCache();
    const shell = await readLibraryShellState();
    expect(shell?.summary.trackCount).toBe(3);
    expect(Object.keys(shell?.state.tracks ?? {})).toEqual([]);
    expect(shell?.folderTrees[0]).toMatchObject({
      path: "/music",
      trackCount: 3,
      directTrackCount: 2,
    });
    expect(shell?.folderTrees[0]?.children[0]).toMatchObject({
      name: "sub",
      trackCount: 1,
    });

    // Track index lookup + live smart-playlist draft count + folder trees + duplicates.
    expect(
      await queryLibraryTrackIndex(
        { sourceType: "library-tracks", sortColumn: "bpm", sortDirection: "desc" },
        "t2",
      ),
    ).toBe(1);
    expect(
      await countSmartPlaylistDraft("all", [
        { id: "d1", field: "genre", operator: "contains", value: "techno" },
      ]),
    ).toBe(2);
    expect((await getLibraryFolderTrees())?.length).toBe(1);

    // Duplicate detection in SQLite
    await writeLibraryPatch({
      tracks: {
        upserts: {
          t1dup: track("t1dup", {
            folderId: "f1",
            path: "/music/copy-alpha.mp3",
            fileName: "copy-alpha.mp3",
            title: "Alpha!",
            artist: "dj nova",
            duration: 301,
          }),
        },
        deletes: [],
      },
    });
    const duplicates = await findLibraryDuplicates();
    expect(duplicates?.length).toBe(1);
    expect(duplicates?.[0]?.map((t) => t.id).sort()).toEqual(["t1", "t1dup"]);
  });
});
