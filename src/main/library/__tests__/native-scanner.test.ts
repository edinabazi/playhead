// @vitest-environment node
import { mkdir, mkdtemp, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { loadNativeModule } from "../../native/native";
import { scanFolderPathNatively } from "../native-scanner";
import { scanFolderPath, type ScanArtwork } from "../scanner";

// These run against the built Rust core and are skipped when it has not been built.
const native = loadNativeModule();
const tempDirectories: string[] = [];
// Nothing stored yet, so both scanners read every file.
const artwork: ScanArtwork = {
  getArtwork: async () => undefined,
  getStoredArtwork: async () => undefined,
  getAvailableArtwork: async () => undefined,
  getContentAddressedArtwork: async () => undefined,
};

afterEach(async () => {
  await Promise.all(
    tempDirectories.splice(0).map((directory) => rm(directory, { recursive: true, force: true })),
  );
});

async function createTempDirectory(): Promise<string> {
  const directory = await mkdtemp(join(tmpdir(), "playhead-native-scanner-"));
  tempDirectories.push(directory);
  return directory;
}

const syncsafe = (size: number) =>
  Buffer.from([(size >> 21) & 0x7f, (size >> 14) & 0x7f, (size >> 7) & 0x7f, size & 0x7f]);

function textFrame(id: string, value: string): Buffer {
  const body = Buffer.concat([Buffer.from([3]), Buffer.from(value, "utf8")]);
  return Buffer.concat([
    Buffer.from(id, "latin1"),
    syncsafe(body.length),
    Buffer.from([0, 0]),
    body,
  ]);
}

/** A tiny but valid MP3: an ID3v2.4 tag followed by silent MPEG-1 Layer III frames. */
function mp3(frames: Buffer[]): Buffer {
  const body = Buffer.concat(frames);
  const tag = Buffer.concat([
    Buffer.from("ID3", "latin1"),
    Buffer.from([4, 0, 0]),
    syncsafe(body.length),
    body,
  ]);
  // 128 kbit/s, 44.1 kHz, no padding: 417 bytes per frame.
  const frame = Buffer.alloc(417);
  frame.set([0xff, 0xfb, 0x90, 0x00]);
  return Buffer.concat([tag, ...Array.from({ length: 40 }, () => frame)]);
}

describe.skipIf(!native)("native scanner", () => {
  it("reads the same tags as the JavaScript scanner and skips tool folders", async () => {
    const directory = await createTempDirectory();
    await mkdir(join(directory, "Album"));
    await mkdir(join(directory, "dist"));
    await writeFile(
      join(directory, "Album", "01 Song.mp3"),
      mp3([
        textFrame("TIT2", "Song"),
        textFrame("TPE1", "Artist A\0Artist B"),
        textFrame("TALB", "Album"),
        textFrame("TCON", "Dubstep\0Garage"),
        textFrame("TRCK", "1/9"),
        textFrame("TPOS", "2/2"),
        textFrame("TDRC", "2021-05-01"),
        textFrame("TBPM", "140"),
      ]),
    );
    await writeFile(
      join(directory, "Album", "broken.flac"),
      Buffer.from("this is definitely not an audio file, just some words"),
    );
    await writeFile(join(directory, "Album", "notes.txt"), "not music");
    await writeFile(join(directory, "dist", "ignored.mp3"), mp3([]));

    const artworkDirectory = join(directory, ".artwork");
    const scanned = await scanFolderPathNatively(
      directory,
      undefined,
      {},
      {
        native: native!,
        artworkDirectory,
      },
    );
    const reference = await scanFolderPath(directory, undefined, {}, { artwork });

    expect(scanned.folder).toEqual(reference.folder);
    expect(scanned.tracks.map((track) => track.fileName)).toEqual(["01 Song.mp3", "broken.flac"]);
    const [song, broken] = scanned.tracks;
    const [referenceSong, referenceBroken] = reference.tracks;
    expect(song).toMatchObject({
      title: "Song",
      artist: "Artist A",
      album: "Album",
      genre: "Dubstep, Garage",
      trackNumber: 1,
      diskNumber: 2,
      year: 2021,
      bpm: 140,
      audioFormat: "MPEG",
    });
    const { duration, bitRate, ...songTags } = song;
    const {
      duration: referenceDuration,
      bitRate: referenceBitRate,
      ...referenceTags
    } = referenceSong;
    expect(songTags).toEqual(referenceTags);
    expect(duration).toBeCloseTo(referenceDuration, 1);
    expect(bitRate).toBe(referenceBitRate);
    expect(broken).toEqual(referenceBroken);
  });

  it("reuses unchanged tracks and stores embedded covers once", async () => {
    const directory = await createTempDirectory();
    // A 1x1 PNG.
    const png = Buffer.from(
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII=",
      "base64",
    );
    const apicBody = Buffer.concat([
      Buffer.from([0]),
      Buffer.from("image/png\0", "latin1"),
      Buffer.from([3, 0]),
      png,
    ]);
    const apic = Buffer.concat([
      Buffer.from("APIC", "latin1"),
      syncsafe(apicBody.length),
      Buffer.from([0, 0]),
      apicBody,
    ]);
    await writeFile(join(directory, "a.mp3"), mp3([textFrame("TIT2", "A"), apic]));
    await writeFile(join(directory, "b.mp3"), mp3([textFrame("TIT2", "B"), apic]));
    const artworkDirectory = join(directory, ".artwork");

    const first = await scanFolderPathNatively(
      directory,
      undefined,
      {},
      {
        native: native!,
        artworkDirectory,
      },
    );
    expect(first.tracks[0].artwork?.src).toMatch(/^playhead-artwork:\/\/image\//);
    expect(first.tracks[0].artwork).toEqual(first.tracks[1].artwork);
    expect((await readdir(artworkDirectory)).filter((name) => name.endsWith(".png"))).toHaveLength(
      1,
    );

    const existing = Object.fromEntries(first.tracks.map((track) => [track.id, track]));
    const second = await scanFolderPathNatively(directory, undefined, existing, {
      native: native!,
      artworkDirectory,
    });
    expect(second.tracks[0]).toBe(existing[first.tracks[0].id]);
  });

  it("refuses a code project like the JavaScript scanner", async () => {
    const directory = await createTempDirectory();
    await writeFile(join(directory, "package.json"), "{}");
    await expect(
      scanFolderPathNatively(
        directory,
        undefined,
        {},
        { native: native!, artworkDirectory: directory },
      ),
    ).rejects.toThrow("That looks like a project folder. Choose a dedicated music folder instead.");
  });
});
