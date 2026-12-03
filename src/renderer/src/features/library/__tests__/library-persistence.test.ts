import { describe, expect, it, vi } from "vitest";
import {
  emptyLibraryState,
  type LibraryState,
  type LibraryTrack,
} from "../../../../../shared/library";
import { createLibrarySaver, diffLibraryState } from "../library-persistence";

function track(id: string, title = id): LibraryTrack {
  return {
    id,
    path: `/m/${id}.mp3`,
    fileName: `${id}.mp3`,
    title,
    artist: "",
    duration: 1,
    folderId: "f",
  };
}

function library(tracks: LibraryTrack[]): LibraryState {
  return { ...emptyLibraryState(), tracks: Object.fromEntries(tracks.map((t) => [t.id, t])) };
}

describe("diffLibraryState", () => {
  it("lists only changed, added and removed tracks", () => {
    const previous = library([track("a"), track("b"), track("c")]);
    const next: LibraryState = {
      ...previous,
      tracks: { a: previous.tracks.a, b: track("b", "B2"), d: track("d") },
    };

    expect(diffLibraryState(previous, next)).toEqual({
      tracks: { upserts: { b: next.tracks.b, d: next.tracks.d }, deletes: ["c"] },
    });
  });

  it("includes other keys only when their identity changed", () => {
    const previous = library([track("a")]);
    const next = { ...previous, favoriteTrackIds: ["a"] };

    expect(diffLibraryState(previous, next)).toEqual({ favoriteTrackIds: ["a"] });
    expect(diffLibraryState(previous, { ...previous })).toBeNull();
  });
});

describe("createLibrarySaver", () => {
  it("sends the full state first, then patches, and the full state again after a failure", async () => {
    const api = {
      saveLibraryState: vi.fn().mockResolvedValue(undefined),
      saveLibraryPatch: vi.fn().mockResolvedValue(undefined),
    };
    const saver = createLibrarySaver(() => api);
    const first = library([track("a")]);
    await saver.save(first);
    expect(api.saveLibraryState).toHaveBeenCalledWith(first);

    const second = { ...first, favoriteTrackIds: ["a"] };
    await saver.save(second);
    expect(api.saveLibraryPatch).toHaveBeenCalledWith({ favoriteTrackIds: ["a"] });

    api.saveLibraryPatch.mockRejectedValueOnce(new Error("disk full"));
    await expect(saver.save({ ...second, favoriteTrackIds: [] })).rejects.toThrow("disk full");
    const fourth = { ...second, tags: [] };
    await saver.save(fourth);
    expect(api.saveLibraryState).toHaveBeenLastCalledWith(fourth);
  });

  it("starts from a state the main process already holds", async () => {
    const api = {
      saveLibraryState: vi.fn().mockResolvedValue(undefined),
      saveLibraryPatch: vi.fn().mockResolvedValue(undefined),
    };
    const saver = createLibrarySaver(() => api);
    const loaded = library([track("a")]);
    saver.markSaved(loaded);
    await saver.save(loaded);

    expect(api.saveLibraryState).not.toHaveBeenCalled();
    expect(api.saveLibraryPatch).not.toHaveBeenCalled();
  });

  it("never infers deletes or calls saveLibraryState in paged shell mode", async () => {
    const api = {
      saveLibraryState: vi.fn().mockResolvedValue(undefined),
      saveLibraryPatch: vi.fn().mockResolvedValue(undefined),
    };
    const saver = createLibrarySaver(() => api);
    const shell = library([track("a"), track("b")]);
    saver.markShellSaved(shell);

    // Dropping "b" from the partial renderer cache must NOT delete "b" from SQLite.
    const next = { ...shell, tracks: { a: shell.tracks.a }, favoriteTrackIds: ["a"] };
    await saver.save(next);
    expect(api.saveLibraryState).not.toHaveBeenCalled();
    expect(api.saveLibraryPatch).toHaveBeenCalledWith({ favoriteTrackIds: ["a"] });

    // Explicit track upserts/deletes (e.g. from scan or folder removal) are forwarded verbatim.
    const added = track("c", "New");
    await saver.save(next, { upserts: { c: added }, deletes: ["b"] });
    expect(api.saveLibraryPatch).toHaveBeenLastCalledWith({
      tracks: { upserts: { c: added }, deletes: ["b"] },
    });
    expect(api.saveLibraryState).not.toHaveBeenCalled();
  });
});
