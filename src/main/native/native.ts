import { existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type {
  NativeAnalysisRequest,
  NativeDspSettings,
  NativePlaybackStatus,
} from "../../shared/native";

export type NativeKeyedJson = { key: string; json: string };
export type NativeLibraryPatch = {
  replaceTracks?: boolean;
  upserts?: NativeKeyedJson[];
  deletes?: string[];
  state?: NativeKeyedJson[];
};

export type NativeLibraryDatabase = {
  isInitialized(): boolean;
  trackCount(): number;
  loadJson(): Promise<string>;
  loadJsonSync(): string;
  applyPatch(patch: NativeLibraryPatch): Promise<void>;
  applyPatchSync(patch: NativeLibraryPatch): void;
  backupTo(path: string): void;
  close(): void;
};

export type NativePlayer = {
  setEventListener(listener: ((event: string) => void) | null): void;
  takeEvents(): string[];
  load(path: string, token: number, position?: number, fallbackDuration?: number): void;
  play(): void;
  pause(): void;
  seek(seconds: number): void;
  setRate(rate: number, preservePitch: boolean): void;
  unload(): void;
  setDsp(settings: NativeDspSettings): void;
  status(): NativePlaybackStatus;
  dispose(): void;
};

export type NativeAnalysisOutput = {
  duration: number;
  sampleRate: number;
  channels: number;
  peaks?: Float32Array | null;
  tempo?: number | null;
  bpm?: number | null;
  key?: { tonic: number; mode: "major" | "minor"; camelot: string; name: string } | null;
  loudnessDb?: number | null;
};

export type NativeModule = {
  nativeVersion(): string;
  analyzeFile(
    path: string,
    options?: NativeAnalysisRequest,
    jobId?: number,
  ): Promise<NativeAnalysisOutput>;
  cancelAnalysis(jobId: number): void;
  NativePlayer: new () => NativePlayer;
  LibraryDatabase: new (path: string) => NativeLibraryDatabase;
};

let loaded: NativeModule | null | undefined;

function candidatePaths(): string[] {
  const fileName = "playhead.node";
  const platformDir = `${process.platform}-${process.arch}`;
  const paths: string[] = [];
  if (process.env.PLAYHEAD_NATIVE_PATH) paths.push(process.env.PLAYHEAD_NATIVE_PATH);
  // Packaged app: electron-builder copies the module to resources/native.
  if (process.resourcesPath) paths.push(join(process.resourcesPath, "native", fileName));
  // Development and tests: the repository's native/build directory.
  let directory = dirname(fileURLToPath(import.meta.url));
  for (let depth = 0; depth < 5; depth += 1) {
    paths.push(join(directory, "native", "build", platformDir, fileName));
    directory = dirname(directory);
  }
  paths.push(join(process.cwd(), "native", "build", platformDir, fileName));
  return paths;
}

/**
 * Loads the Rust core, or returns null when it is missing or fails to load. Every caller keeps
 * a JavaScript fallback, so the app still works without it.
 */
export function loadNativeModule(): NativeModule | null {
  if (loaded !== undefined) return loaded;
  loaded = null;
  if (process.env.PLAYHEAD_DISABLE_NATIVE === "1") return loaded;
  for (const path of candidatePaths()) {
    if (!existsSync(path)) continue;
    try {
      const module = { exports: {} as NativeModule };
      process.dlopen(module, path);
      loaded = module.exports;
      return loaded;
    } catch (error) {
      console.warn("Could not load the native core; using the JavaScript fallback.", {
        path,
        error,
      });
    }
  }
  return loaded;
}

/** For tests: forget the cached module so the next call honours changed environment variables. */
export function resetNativeModuleForTests(): void {
  loaded = undefined;
}

export function nativeErrorCode(error: unknown): string | null {
  const message = error instanceof Error ? error.message : String(error);
  const match = /^([A-Z]+):/.exec(message);
  return match ? match[1] : null;
}
