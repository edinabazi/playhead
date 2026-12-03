import { afterEach, expect, it, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  parseFile: vi.fn(),
  disc: vi.fn(),
  save: vi.fn(),
  dispose: vi.fn(),
  native: null as null | { writeTrackTags: ReturnType<typeof vi.fn> },
}));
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
