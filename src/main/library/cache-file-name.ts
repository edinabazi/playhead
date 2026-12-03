import { createHash } from "node:crypto";

/** The longest file name most file systems accept, in bytes. */
const maxFileNameBytes = 255;

/**
 * The cache file name for a track. Track ids are usually file paths, and a long path encodes to a
 * name the file system refuses, so those are named by a hash of the id instead. Shorter names stay
 * as they were, so existing caches keep working. The Rust core names files the same way.
 */
export function cacheFileName(trackId: string, extension: string): string {
  const encoded = encodeURIComponent(trackId);
  if (encoded.length + extension.length <= maxFileNameBytes) return `${encoded}${extension}`;
  return `sha1-${createHash("sha1").update(trackId, "utf8").digest("hex")}${extension}`;
}
