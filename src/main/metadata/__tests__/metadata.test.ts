import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, expect, it, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  parseFile: vi.fn(),
  disc: vi.fn(),
  save: vi.fn(),
  dispose: vi.fn(),
  native: null as null | {
    writeTrackTags: ReturnType<typeof vi.fn>;
    readTrackTags?: ReturnType<typeof vi.fn>;
    inspectTrackMetadata?: ReturnType<typeof vi.fn>;
  },
}));
vi.mock("../../artwork", () => ({ getArtworkDirectory: () => "/artwork" }));
vi.mock("../../native/native", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../native/native")>()),
  loadNativeModule: () => mocks.native,
}));
vi.mock("music-metadata", () => ({ parseFile: mocks.parseFile }));
vi.mock("../../library/scanner", () => ({ buildTrack: vi.fn() }));
vi.mock("node-taglib-sharp", () => ({
  ByteVector: {},
  Picture: {},
  PictureType: {},
  File: {
    createFromPath: () => ({
      tag: {
        set disc(value: number) {
          mocks.disc(value);
        },
      },
      save: mocks.save,
      dispose: mocks.dispose,
    }),
  },
}));

import { readTrackMetadata, saveTrackMetadata } from "../metadata";
afterEach(() => vi.resetAllMocks());

afterEach(() => {
  mocks.native = null;
});

it("does not erase a native text Disc tag when saving unrelated metadata", async () => {
  mocks.parseFile.mockResolvedValue({
    common: { title: "Track", track: {}, disk: {} },
    format: {},
    native: { "ID3v2.4": [{ id: "TPOS", value: "Warm-up" }] },
  });
  const metadata = await readTrackMetadata("track.mp3");
  await saveTrackMetadata("track.mp3", "folder", { ...metadata.editable, album: "New album" });
  expect(mocks.disc).not.toHaveBeenCalled();
  expect(mocks.save).toHaveBeenCalledOnce();
  expect(mocks.dispose).toHaveBeenCalledOnce();
  await saveTrackMetadata("track.mp3", "folder", { ...metadata.editable, diskNumber: "3" });
  expect(mocks.disc).toHaveBeenCalledWith(3);
});

it("writes only the changed fields with the Rust core", async () => {
  mocks.native = { writeTrackTags: vi.fn().mockResolvedValue(undefined) };
  mocks.parseFile.mockResolvedValue({
    common: {
      title: "Track",
      artist: "A",
      genre: ["House", "Disco"],
      year: 2001,
      track: { no: 4 },
      disk: {},
    },
    format: {},
    native: {},
  });
  const metadata = await readTrackMetadata("track.mp3");
  const artwork = { mimeType: "image/png", data: new Uint8Array([1, 2]).buffer };
  await saveTrackMetadata("track.mp3", "folder", {
    ...metadata.editable,
    artist: "A; B",
    trackNumber: "",
    bpm: "-3",
    comment: " Hi ",
    artwork,
  });
  expect(mocks.native.writeTrackTags).toHaveBeenCalledWith("track.mp3", {
    artists: ["A", "B"],
    track: 0,
    bpm: 0,
    comment: "Hi",
    picture: { mimeType: "image/png", data: Buffer.from([1, 2]) },
  });
  expect(mocks.save).not.toHaveBeenCalled();
});

it("falls back to taglib for files the Rust core refuses", async () => {
  mocks.native = {
    writeTrackTags: vi.fn().mockRejectedValue(new Error("EUNSUPPORTED: cut short")),
  };
  mocks.parseFile.mockResolvedValue({ common: { track: {}, disk: {} }, format: {}, native: {} });
  const metadata = await readTrackMetadata("track.mp3");
  await saveTrackMetadata("track.mp3", "folder", { ...metadata.editable, title: "New" });
  expect(mocks.save).toHaveBeenCalledOnce();

  mocks.native.writeTrackTags.mockRejectedValue(new Error("EACCES: permission denied"));
  await expect(
    saveTrackMetadata("track.mp3", "folder", { ...metadata.editable, title: "New" }),
  ).rejects.toThrow("EACCES");
  expect(mocks.save).toHaveBeenCalledOnce();
});

it("reads the editor fields and rebuilds the saved track with the Rust reader", async () => {
  const directory = await mkdtemp(join(tmpdir(), "playhead-metadata-"));
  const path = join(directory, "track.mp3");
  await writeFile(path, "audio");
  const tags = {
    ok: true,
    title: "Rust Title",
    artist: "A",
    genre: "House, Disco",
    year: 2001,
    trackNumber: 4,
    bpm: Number.NaN,
    comment: "Note",
    duration: 3,
    container: "MPEG",
    artworkPath: "/artwork/cover-abc.png",
  };
  mocks.native = {
    writeTrackTags: vi.fn().mockResolvedValue(undefined),
    readTrackTags: vi.fn().mockResolvedValue(tags),
  };
  mocks.parseFile.mockResolvedValue({
    common: { title: "music-metadata title", track: {}, disk: {} },
    format: {},
    native: {},
  });
  try {
    const metadata = await readTrackMetadata(path);
    expect(metadata.editable).toEqual({
      title: "Rust Title",
      artist: "A",
      album: "",
      albumArtist: "",
      genre: "House, Disco",
      year: "2001",
      trackNumber: "4",
      diskNumber: "",
      composer: "",
      bpm: "",
      comment: "Note",
    });

    const track = await saveTrackMetadata(path, "folder", { ...metadata.editable, album: "New" });
    expect(mocks.native.writeTrackTags).toHaveBeenCalledWith(path, { album: "New" });
    expect(mocks.native.readTrackTags).toHaveBeenLastCalledWith(
      { path, includePicture: true },
      "/artwork",
    );
    expect(track).toMatchObject({
      path,
      folderId: "folder",
      title: "Rust Title",
      genre: "House, Disco",
      trackNumber: 4,
      audioFormat: "MPEG",
      fileSize: 5,
    });
    expect(track.artwork?.src).toMatch(/^playhead-artwork:\/\/image\//);
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});

it("reads full inspector metadata with the Rust core without calling music-metadata", async () => {
  mocks.native = {
    writeTrackTags: vi.fn(),
    inspectTrackMetadata: vi.fn().mockResolvedValue({
      tags: {
        ok: true,
        title: "Native Inspector Title",
        artist: "DJ Rust",
        album: "Core",
        genre: "Techno",
        year: 2026,
        trackNumber: 2,
        diskNumber: 1,
        bpm: 132,
        comment: "Clean",
        duration: 180,
        container: "FLAC",
      },
      format: [
        { id: "container", value: "FLAC" },
        { id: "codec", value: "FLAC" },
        { id: "lossless", value: "true" },
      ],
      common: [
        { id: "title", value: "Native Inspector Title" },
        { id: "artist", value: "DJ Rust" },
      ],
      native: [
        { id: "TITLE", value: "Native Inspector Title" },
        { id: "BPM", value: "132" },
      ],
    }),
  };
  const metadata = await readTrackMetadata("track.flac");
  expect(mocks.parseFile).not.toHaveBeenCalled();
  expect(metadata.editable.title).toBe("Native Inspector Title");
  expect(metadata.editable.bpm).toBe("132");
  expect(metadata.format).toEqual({ container: "FLAC", codec: "FLAC", lossless: "true" });
  expect(metadata.common).toEqual({ title: "Native Inspector Title", artist: "DJ Rust" });
  expect(metadata.native).toEqual([
    { id: "TITLE", value: "Native Inspector Title" },
    { id: "BPM", value: "132" },
  ]);
  expect(metadata.canSave).toBe(true);
});
