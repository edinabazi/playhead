#!/usr/bin/env node
/**
 * Generates electron-builder compatible update manifests (`latest-mac.yml`, `latest.yml`,
 * `latest-linux.yml`, and optional `beta-*.yml` copies for prereleases) using pure Node stdlib.
 *
 * Usage:
 *   node scripts/packaging/generate-manifest.mjs \
 *     --platform mac|win|linux \
 *     --version 1.0.0-beta.1 \
 *     --dir release \
 *     [--channel beta] \
 *     file1 [file2 ...]
 */

import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

const args = process.argv.slice(2);
let platform = "";
let version = "";
let outDir = "release";
let channel = "";
const inputFiles = [];

for (let i = 0; i < args.length; i += 1) {
  const arg = args[i];
  if (arg === "--platform") platform = args[++i] || "";
  else if (arg === "--version") version = (args[++i] || "").replace(/^v/, "");
  else if (arg === "--dir") outDir = args[++i] || "release";
  else if (arg === "--channel") channel = args[++i] || "";
  else inputFiles.push(arg);
}

if (!platform || !version || inputFiles.length === 0) {
  console.error(
    "Usage: generate-manifest.mjs --platform mac|win|linux --version <ver> --dir <dir> [--channel beta] <files...>",
  );
  process.exit(1);
}

const files = inputFiles.map((filePath) => {
  const resolved = path.isAbsolute(filePath) ? filePath : path.join(outDir, filePath);
  const bytes = fs.readFileSync(resolved);
  const sha512 = crypto.createHash("sha512").update(bytes).digest("base64");
  return {
    url: path.basename(resolved),
    sha512,
    size: bytes.length,
  };
});

const primary = files[0];
const releaseDate = new Date().toISOString();

const lines = [
  `version: ${version}`,
  "files:",
  ...files.flatMap((f) => [`  - url: ${f.url}`, `    sha512: ${f.sha512}`, `    size: ${f.size}`]),
  `path: ${primary.url}`,
  `sha512: ${primary.sha512}`,
  `releaseDate: '${releaseDate}'`,
  "",
];
const yaml = lines.join("\n");

const suffix = platform === "mac" ? "-mac.yml" : platform === "linux" ? "-linux.yml" : ".yml";
const names = [`latest${suffix}`];
if (channel) {
  names.push(`${channel}${suffix}`);
}

fs.mkdirSync(outDir, { recursive: true });
for (const name of names) {
  const target = path.join(outDir, name);
  fs.writeFileSync(target, yaml, "utf8");
  console.log(`Wrote ${target}`);
}
