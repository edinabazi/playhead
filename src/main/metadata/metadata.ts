import { stat } from "node:fs/promises";
import { extname } from "node:path";
import { parseFile } from "music-metadata";
import { ByteVector, File as TagFile, Picture, PictureType } from "node-taglib-sharp";
import type { EditableTrackMetadata, LibraryTrack, TrackMetadata } from "../../shared/library";
import { writableMetadataExtensions } from "../library/constants";
import { trackFromTags } from "../library/native-scanner";
import { buildTrack } from "../library/scanner";
import {
  loadNativeModule,
  nativeErrorCode,
  type NativeTagChanges,
  type NativeTrackTags,
} from "../native/native";

function stringifyMetadataValue(value: unknown): string {
  if (value == null) return "";
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  if (Array.isArray(value)) return value.map(stringifyMetadataValue).filter(Boolean).join(", ");
  if (typeof value === "object") {
    if ("text" in value) return stringifyMetadataValue(value.text);
    if ("description" in value) return stringifyMetadataValue(value.description);
    try {
      return JSON.stringify(value);
    } catch {
      return String(value);
    }
  }
  return String(value);
}

function isBinaryMetadataValue(value: unknown): boolean {
  if (!value || typeof value !== "object") return false;
  if (value instanceof Uint8Array || Buffer.isBuffer(value)) return true;
  if (Array.isArray(value)) return value.some(isBinaryMetadataValue);
  if ("data" in value || "picture" in value || "imageBuffer" in value) return true;
  return false;
}

function isArtworkMetadataKey(key: string): boolean {
  const normalized = key.toLowerCase();
  return (
    normalized === "picture" ||
    normalized.includes("picture") ||
    normalized.includes("artwork") ||
    normalized.includes("cover") ||
    normalized === "apic"
  );
}

function metadataRecord(values: Record<string, unknown>): Record<string, string> {
  return Object.fromEntries(
    Object.entries(values)
      .filter(([key, value]) => !isArtworkMetadataKey(key) && !isBinaryMetadataValue(value))
      .map(([key, value]) => [key, stringifyMetadataValue(value)])
      .filter(([, value]) => value),
  );
}

function cleanTextValue(value: string): string {
  const trimmed = value.trim();
  if (!trimmed.startsWith("{")) return trimmed;

  try {
    const parsed = JSON.parse(trimmed) as unknown;
    if (parsed && typeof parsed === "object" && "text" in parsed) {
      return stringifyMetadataValue(parsed.text).trim();
    }
  } catch {
    // Keep the user's literal text when it is not JSON from parsed metadata.
  }

  return trimmed;
}

function editableFromCommon(common: Record<string, unknown>): EditableTrackMetadata {
  return {
    title: stringifyMetadataValue(common.title),
    artist: stringifyMetadataValue(common.artist),
    album: stringifyMetadataValue(common.album),
    albumArtist: stringifyMetadataValue(common.albumartist),
    genre: stringifyMetadataValue(common.genre),
    year: stringifyMetadataValue(common.year),
    trackNumber: stringifyMetadataValue((common.track as { no?: number } | undefined)?.no),
    diskNumber: stringifyMetadataValue((common.disk as { no?: number } | undefined)?.no),
    composer: stringifyMetadataValue(common.composer),
    bpm: stringifyMetadataValue(common.bpm),
    comment: stringifyMetadataValue(common.comment),
  };
}

function numberText(value: number | null | undefined): string {
  return value != null && Number.isFinite(value) ? String(value) : "";
}

/** The editor's fields from the Rust reader, which the library list reads tags with too. */
function editableFromNativeTags(tags: NativeTrackTags): EditableTrackMetadata {
  return {
    title: tags.title ?? "",
    artist: tags.artist ?? "",
    album: tags.album ?? "",
    albumArtist: tags.albumArtist ?? "",
    genre: tags.genre ?? "",
    year: numberText(tags.year),
    trackNumber: numberText(tags.trackNumber),
    diskNumber: numberText(tags.diskNumber),
    composer: tags.composer ?? "",
    bpm: numberText(tags.bpm),
    comment: tags.comment ?? "",
  };
}

/** The file's tags from the Rust reader, or null when it is not loaded or cannot read the file. */
async function readNativeTags(
  filePath: string,
  artworkDirectory?: string,
): Promise<NativeTrackTags | null> {
  const native = loadNativeModule();
  if (!native?.readTrackTags) return null;
  try {
    const tags = await native.readTrackTags(
      { path: filePath, includePicture: Boolean(artworkDirectory) },
      artworkDirectory,
    );
    return tags.ok ? tags : null;
  } catch {
    return null;
  }
}

async function readEditableMetadata(filePath: string): Promise<EditableTrackMetadata> {
  const tags = await readNativeTags(filePath);
  return tags ? editableFromNativeTags(tags) : (await readTrackMetadata(filePath)).editable;
}

/** The library track for a file just saved, read the same way a scan reads it. */
async function buildSavedTrack(filePath: string, folderId: string): Promise<LibraryTrack> {
  if (loadNativeModule()?.readTrackTags) {
    const { getArtworkDirectory } = await import("../artwork");
    const [tags, fileInfo] = await Promise.all([
      readNativeTags(filePath, getArtworkDirectory()),
      stat(filePath),
    ]);
    if (tags) {
      const file = { path: filePath, size: fileInfo.size, mtimeMs: fileInfo.mtimeMs };
      return trackFromTags(file, tags, folderId, undefined, undefined);
    }
  }
  return buildTrack(filePath, folderId);
}

export async function readTrackMetadata(filePath: string): Promise<TrackMetadata> {
  const canSave = writableMetadataExtensions.has(extname(filePath).toLowerCase());
  const saveUnsupportedReason = canSave
    ? undefined
    : "Saving is currently supported for MP3, FLAC, and WAV files.";

  const native = loadNativeModule();
  if (native?.inspectTrackMetadata) {
    try {
      const inspected = await native.inspectTrackMetadata(filePath);
      return {
        editable: editableFromNativeTags(inspected.tags),
        format: Object.fromEntries(inspected.format.map(({ id, value }) => [id, value])),
        common: Object.fromEntries(inspected.common.map(({ id, value }) => [id, value])),
        native: inspected.native.map(({ id, value }) => ({ id, value })),
        canSave,
        saveUnsupportedReason,
      };
    } catch {
      // Fall back to music-metadata for damaged files the native reader refuses.
    }
  }

  const [metadata, tags] = await Promise.all([
    parseFile(filePath, { duration: true }),
    readNativeTags(filePath),
  ]);

  return {
    editable: tags
      ? editableFromNativeTags(tags)
      : editableFromCommon(metadata.common as unknown as Record<string, unknown>),
    format: metadataRecord(metadata.format as unknown as Record<string, unknown>),
    common: metadataRecord(metadata.common as unknown as Record<string, unknown>),
    native: Object.values(metadata.native)
      .flat()
      .filter((tag) => !isArtworkMetadataKey(tag.id) && !isBinaryMetadataValue(tag.value))
      .map((tag) => ({ id: tag.id, value: stringifyMetadataValue(tag.value) }))
      .filter((tag) => tag.value),
    canSave,
    saveUnsupportedReason,
  };
}

function cleanEditableMetadata(metadata: EditableTrackMetadata): EditableTrackMetadata {
  return {
    title: cleanTextValue(metadata.title),
    artist: cleanTextValue(metadata.artist),
    album: cleanTextValue(metadata.album),
    albumArtist: cleanTextValue(metadata.albumArtist),
    genre: cleanTextValue(metadata.genre),
    year: cleanTextValue(metadata.year),
    trackNumber: cleanTextValue(metadata.trackNumber),
    diskNumber: cleanTextValue(metadata.diskNumber),
    composer: cleanTextValue(metadata.composer),
    bpm: cleanTextValue(metadata.bpm),
    comment: cleanTextValue(metadata.comment),
  };
}

function splitList(value: string): string[] {
  return value
    .split(/[;,]/)
    .map((item) => item.trim())
    .filter(Boolean);
}

function optionalNumber(value: string): number {
  const parsed = Number.parseInt(value, 10);
  return Number.isFinite(parsed) ? parsed : 0;
}

/** A tag number: zero (which removes the field) unless the text starts with a positive number. */
function tagNumber(value: string): number {
  return Math.min(Math.max(optionalNumber(value), 0), 0xffff_ffff);
}

/**
 * The fields the user changed, compared with what the file held. Unchanged fields are not
 * rewritten, so their exact stored form (full dates, separators, encodings) is kept.
 */
export function tagChanges(
  next: EditableTrackMetadata,
  previous: EditableTrackMetadata,
  artwork: EditableTrackMetadata["artwork"],
): NativeTagChanges {
  const before = cleanEditableMetadata(previous);
  const changed = (key: keyof Omit<EditableTrackMetadata, "artwork">) => next[key] !== before[key];
  const changes: NativeTagChanges = {};
  if (changed("title")) changes.title = next.title;
  if (changed("artist")) changes.artists = splitList(next.artist);
  if (changed("album")) changes.album = next.album;
  if (changed("albumArtist")) changes.albumArtists = splitList(next.albumArtist);
  if (changed("genre")) changes.genres = splitList(next.genre);
  if (changed("year")) changes.year = tagNumber(next.year);
  if (changed("trackNumber")) changes.track = tagNumber(next.trackNumber);
  if (changed("diskNumber")) changes.disc = tagNumber(next.diskNumber);
  if (changed("composer")) changes.composers = splitList(next.composer);
  if (changed("bpm")) changes.bpm = tagNumber(next.bpm);
  if (changed("comment")) changes.comment = next.comment;
  if (artwork) changes.picture = { mimeType: artwork.mimeType, data: Buffer.from(artwork.data) };
  return changes;
}

export async function saveTrackMetadata(
  filePath: string,
  folderId: string,
  metadata: EditableTrackMetadata,
): Promise<LibraryTrack> {
  if (!writableMetadataExtensions.has(extname(filePath).toLowerCase())) {
    throw new Error("Saving is currently supported for MP3, FLAC, and WAV files.");
  }

  const next = cleanEditableMetadata(metadata);
  const previous = await readEditableMetadata(filePath);

  const native = loadNativeModule();
  if (native) {
    try {
      await native.writeTrackTags(filePath, tagChanges(next, previous, metadata.artwork));
      return buildSavedTrack(filePath, folderId);
    } catch (error) {
      // Files the Rust writer refuses (damaged structure) are left to taglib; I/O errors are real.
      if (nativeErrorCode(error) !== "EUNSUPPORTED") throw error;
    }
  }

  const file = TagFile.createFromPath(filePath);

  try {
    file.tag.title = next.title;
    file.tag.performers = splitList(next.artist);
    file.tag.album = next.album;
    file.tag.albumArtists = splitList(next.albumArtist);
    file.tag.genres = splitList(next.genre);
    file.tag.year = optionalNumber(next.year);
    file.tag.track = optionalNumber(next.trackNumber);
    // Leave the native Disc tag untouched when this field was not edited.
    // Its parsed numeric value may be empty even though the original tag contains a mood.
    if (next.diskNumber !== previous.diskNumber) {
      file.tag.disc = optionalNumber(next.diskNumber);
    }
    file.tag.composers = splitList(next.composer);
    file.tag.beatsPerMinute = optionalNumber(next.bpm);
    file.tag.comment = next.comment;

    if (metadata.artwork) {
      file.tag.pictures = [
        Picture.fromFullData(
          ByteVector.fromByteArray(Buffer.from(metadata.artwork.data)),
          PictureType.FrontCover,
          metadata.artwork.mimeType,
          "Cover",
        ),
      ];
    }

    file.save();
  } finally {
    file.dispose();
  }

  return buildSavedTrack(filePath, folderId);
}
