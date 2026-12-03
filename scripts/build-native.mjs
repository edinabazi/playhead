#!/usr/bin/env node
// Builds the Rust core (native/) as a Node-API module and copies it to
// native/build/<platform>-<arch>/playhead.node, where the app and electron-builder look for it.
//
//   node scripts/build-native.mjs                 # host platform, release
//   node scripts/build-native.mjs --debug         # host platform, debug
//   node scripts/build-native.mjs --target x86_64-apple-darwin --target aarch64-apple-darwin
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, rmSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, dirname, join } from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const nativeDir = join(root, "native");

const targetPlatforms = {
  "aarch64-apple-darwin": ["darwin", "arm64"],
  "x86_64-apple-darwin": ["darwin", "x64"],
  "x86_64-pc-windows-msvc": ["win32", "x64"],
  "aarch64-pc-windows-msvc": ["win32", "arm64"],
  "x86_64-unknown-linux-gnu": ["linux", "x64"],
  "aarch64-unknown-linux-gnu": ["linux", "arm64"],
};

const args = process.argv.slice(2);
const debug = args.includes("--debug");
const targets = args.flatMap((arg, index) => (arg === "--target" ? [args[index + 1]] : []));

const libraryNames = {
  darwin: "libplayhead_node.dylib",
  linux: "libplayhead_node.so",
  win32: "playhead_node.dll",
};

// Find cargo even when rustup's bin directory is not on PATH (e.g. Homebrew's keg-only rustup).
const extraPaths = [
  join(homedir(), ".cargo", "bin"),
  "/opt/homebrew/opt/rustup/bin",
  "/usr/local/opt/rustup/bin",
];
const env = {
  ...process.env,
  PATH: [process.env.PATH, ...extraPaths].filter(Boolean).join(delimiter),
};
if (process.platform === "darwin" && !env.MACOSX_DEPLOYMENT_TARGET) {
  // Match Electron's minimum macOS version.
  env.MACOSX_DEPLOYMENT_TARGET = "12.0";
}

function run(command, commandArgs) {
  const result = spawnSync(command, commandArgs, {
    cwd: nativeDir,
    env,
    stdio: "inherit",
    shell: process.platform === "win32",
  });
  if (result.status !== 0) {
    throw new Error(
      `${command} ${commandArgs.join(" ")} failed with ${result.status ?? result.signal}`,
    );
  }
}

function build(target) {
  const cargoArgs = ["build", "-p", "playhead-node"];
  if (!debug) cargoArgs.push("--release");
  if (target) {
    run("rustup", ["target", "add", target]);
    cargoArgs.push("--target", target);
  }
  run("cargo", cargoArgs);

  const [platform, arch] = target
    ? (targetPlatforms[target] ?? [])
    : [process.platform, process.arch];
  if (!platform) throw new Error(`Unknown target ${target}`);
  const profile = debug ? "debug" : "release";
  const built = join(
    nativeDir,
    "target",
    ...(target ? [target] : []),
    profile,
    libraryNames[platform],
  );
  if (!existsSync(built)) throw new Error(`Build output not found at ${built}`);
  const outputDir = join(nativeDir, "build", `${platform}-${arch}`);
  mkdirSync(outputDir, { recursive: true });
  // Replace the file rather than overwrite it: macOS kills any process that loads a signed
  // binary changed in place, which happens while a running app still has the old one open.
  rmSync(join(outputDir, "playhead.node"), { force: true });
  copyFileSync(built, join(outputDir, "playhead.node"));
  process.stdout.write(`native: ${join(outputDir, "playhead.node")}\n`);
}

if (targets.length === 0) build(undefined);
else for (const target of targets) build(target);
