import { appendFile, mkdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import {
  defaultAppSettings,
  defaultLibrarySettings,
  emptyLibraryState,
  type AppSettings,
  type LibrarySettings,
  type LibraryState,
  type LibraryStatePatch,
  type LibraryTrack,
  type SelectedSource,
  type SessionSettings,
} from "../../shared/library";
import { electron } from "../electron";
import { materializeStoredArtwork } from "../artwork";
import { normalizeTrackListSettings } from "../../shared/track-list";
import type {
  NativeAlbumPage,
  NativeArtistPage,
  NativeFolderTreeNode,
  NativeLibraryShell,
  NativeLibrarySummary,
  NativeTrackPage,
  NativeTrackQuery,
} from "../../shared/native";
import type { SmartPlaylistRule } from "../../shared/smart-playlist";
import {
  loadNativeModule,
  type NativeKeyedJson,
  type NativeLibraryDatabase,
  type NativeLibraryPatch,
} from "../native/native";

const { app } = electron;
let operationQueue: Promise<void> = Promise.resolve();
let cachedLibraryState: LibraryState | null = null;
let cachedLibraryFilePath = "";
let libraryDatabase: NativeLibraryDatabase | null | undefined;
let libraryDatabaseFilePath = "";

type LibraryRuntimeState = {
  selectedSource: SelectedSource | null;
  session: SessionSettings;
};

type TrackAnalysisJournalEntry = {
  trackId: string;
  bpm: number;
};

function libraryPath(): string {
  return join(app.getPath("userData"), "library.json");
}

function libraryDatabasePath(): string {
  return join(app.getPath("userData"), "library.sqlite");
}

/**
 * The SQLite store in the native core, which writes only changed tracks. Null when the native
 * core is unavailable; library.json is then the store, as before.
 */
function getLibraryDatabase(): NativeLibraryDatabase | null {
  const filePath = libraryDatabasePath();
  if (libraryDatabase !== undefined && libraryDatabaseFilePath === filePath) return libraryDatabase;
  libraryDatabase?.close();
  libraryDatabase = null;
  libraryDatabaseFilePath = filePath;
  const native = loadNativeModule();
  if (!native) return null;
  try {
    libraryDatabase = new native.LibraryDatabase(filePath);
  } catch (error) {
    console.warn("Could not open the library database; using library.json.", error);
    libraryDatabase = null;
  }
  return libraryDatabase;
}

const libraryStateKeys = [
  "folders",
  "playlists",
  "tags",
  "favoriteTrackIds",
  "trackMarkers",
  "smartPlaylists",
  "trackKeys",
  "selectedSource",
  "settings",
] as const satisfies ReadonlyArray<Exclude<keyof LibraryState, "tracks">>;

function encodeTracks(tracks: Iterable<[string, LibraryTrack]>): NativeKeyedJson[] {
  return Array.from(tracks, ([key, track]) => ({ key, json: JSON.stringify(track) }));
}

function encodeStateValue(key: string, value: unknown): NativeKeyedJson {
  return { key, json: JSON.stringify(value ?? null) };
}

function fullDatabasePatch(state: LibraryState): NativeLibraryPatch {
  return {
    replaceTracks: true,
    upserts: encodeTracks(Object.entries(state.tracks)),
    state: libraryStateKeys.map((key) => encodeStateValue(key, state[key])),
  };
}

function libraryBackupPath(): string {
  return `${libraryPath()}.bak`;
}

function libraryRuntimePath(): string {
  return join(app.getPath("userData"), "library-runtime.json");
}

function trackAnalysisJournalPath(): string {
  return join(app.getPath("userData"), "track-analysis.jsonl");
}

export async function readLibraryState(): Promise<LibraryState> {
  await operationQueue.catch(() => undefined);
  return loadLibraryState();
}

async function loadLibraryState(): Promise<LibraryState> {
  const filePath = libraryPath();
  if (cachedLibraryState && cachedLibraryFilePath === filePath) return cachedLibraryState;

  const state = await readStoredLibraryState();
  const [runtimeState, analysisEntries] = await Promise.all([
    readLibraryRuntimeState(),
    readTrackAnalysisJournal(),
  ]);
  const withRuntime = runtimeState
    ? {
        ...state,
        selectedSource: runtimeState.selectedSource,
        settings: { ...state.settings, session: runtimeState.session },
      }
    : state;
  if (
    !withRuntime.settings.library.showSubfolders &&
    withRuntime.selectedSource?.type === "folder"
  ) {
    withRuntime.selectedSource = { type: "folder", id: withRuntime.selectedSource.id };
  }
  cachedLibraryState = applyTrackAnalysisJournal(withRuntime, analysisEntries);
  cachedLibraryFilePath = filePath;
  const database = getLibraryDatabase();
  if (database && analysisEntries.length > 0) {
    // Fold a journal left by the JSON store into the database, then drop it.
    const state = cachedLibraryState;
    const ids = new Set(analysisEntries.map((entry) => entry.trackId));
    const tracks = [...ids].flatMap((id) =>
      state.tracks[id] ? [[id, state.tracks[id]] as [string, LibraryTrack]] : [],
    );
    await database.applyPatch({ upserts: encodeTracks(tracks) });
    await rm(trackAnalysisJournalPath(), { force: true });
  }
  return cachedLibraryState;
}

async function readStoredLibraryState(): Promise<LibraryState> {
  const database = getLibraryDatabase();
  if (database) {
    try {
      if (database.isInitialized()) {
        return await normalizeLibraryState(
          JSON.parse(await database.loadJson()) as Partial<LibraryState>,
        );
      }
    } catch (error) {
      console.warn("Could not read the library database; using library.json.", error);
      return readJsonLibraryState();
    }
  }

  const state = await readJsonLibraryState();
  if (database) {
    // First launch with the database: copy library.json in once. The file stays as a backup.
    try {
      await database.applyPatch(fullDatabasePatch(state));
    } catch (error) {
      console.warn("Could not migrate library.json to the library database.", error);
    }
  }
  return state;
}

async function readJsonLibraryState(): Promise<LibraryState> {
  try {
    const raw = await readFile(libraryPath(), "utf8");
    const parsed = JSON.parse(raw) as Partial<LibraryState>;
    const normalized = await normalizeLibraryState(parsed);
    if (raw.includes('"dataUrl"')) {
      await writeLibraryRuntimeState(normalized);
      await writeLibraryJsonFile(normalized);
    }
    return normalized;
  } catch {
    try {
      const raw = await readFile(libraryBackupPath(), "utf8");
      return normalizeLibraryState(JSON.parse(raw) as Partial<LibraryState>);
    } catch {
      return emptyLibraryState();
    }
  }
}

export async function writeLibraryState(state: LibraryState): Promise<LibraryState> {
  return enqueueOperation(async () => {
    const current = await loadLibraryState();
    const nextState = preserveAnalyzedTrackState(stripEmbeddedArtwork(state), current);
    await writeLibraryRuntimeState(nextState);
    await writeLibraryStateFile(nextState);
    await rm(trackAnalysisJournalPath(), { force: true });
    cacheLibraryState(nextState);
    return nextState;
  });
}

export async function writeLibraryPatch(patch: LibraryStatePatch): Promise<LibraryState> {
  return enqueueOperation(async () => {
    const database = getLibraryDatabase();
    // Fast path: when SQLite is initialized and full state is not cached in main, apply the patch
    // directly to SQLite without loading 100k+ tracks into main-process memory.
    if (database && database.isInitialized() && !cachedLibraryState && database.getTracksByIds) {
      const { tracks: trackPatch, ...changes } = patch;
      const upserts: Array<[string, LibraryTrack]> = [];
      const deletes = trackPatch?.deletes ?? [];
      if (trackPatch) {
        const upsertEntries = Object.entries(trackPatch.upserts);
        if (upsertEntries.length > 0) {
          const existingRows = await database.getTracksByIds(upsertEntries.map(([id]) => id));
          const existingById = new Map<string, LibraryTrack>(
            existingRows.map((raw) => {
              const parsed = JSON.parse(raw) as LibraryTrack;
              return [parsed.id, parsed];
            }),
          );
          for (const [trackId, track] of upsertEntries) {
            const nextTrack = preserveAnalyzedTrack(
              stripTrackArtwork(track),
              existingById.get(trackId),
            );
            upserts.push([trackId, nextTrack]);
          }
        }
      }
      const changedKeys = libraryStateKeys.filter((key) => key in changes);
      await database.applyPatch({
        upserts: encodeTracks(upserts),
        deletes,
        state: changedKeys.map((key) =>
          encodeStateValue(key, (changes as Record<string, unknown>)[key]),
        ),
      });
      if (changedKeys.includes("selectedSource") || changedKeys.includes("settings")) {
        const runtime = await readLibraryRuntimeState();
        const nextSelectedSource =
          "selectedSource" in changes
            ? (changes.selectedSource ?? null)
            : (runtime?.selectedSource ?? null);
        const nextSession =
          "settings" in changes && changes.settings
            ? changes.settings.session
            : (runtime?.session ?? defaultAppSettings().session);
        await writeLibraryRuntimeValues(nextSelectedSource, nextSession);
      }
      return emptyLibraryState();
    }

    const current = await loadLibraryState();
    const { tracks: trackPatch, ...changes } = patch;
    let tracks = current.tracks;
    const upserts: Array<[string, LibraryTrack]> = [];
    const deletes = trackPatch?.deletes ?? [];
    if (trackPatch) {
      tracks = { ...current.tracks };
      for (const trackId of deletes) delete tracks[trackId];
      for (const [trackId, track] of Object.entries(trackPatch.upserts)) {
        const nextTrack = preserveAnalyzedTrack(stripTrackArtwork(track), current.tracks[trackId]);
        tracks[trackId] = nextTrack;
        upserts.push([trackId, nextTrack]);
      }
    }
    const nextState: LibraryState = { ...current, ...changes, tracks };
    const changedKeys = libraryStateKeys.filter((key) => key in changes);
    if (changedKeys.includes("selectedSource") || changedKeys.includes("settings")) {
      await writeLibraryRuntimeState(nextState);
    }

    if (database) {
      await database.applyPatch({
        upserts: encodeTracks(upserts),
        deletes,
        state: changedKeys.map((key) => encodeStateValue(key, nextState[key])),
      });
    } else {
      await writeLibraryStateFile(nextState);
      await rm(trackAnalysisJournalPath(), { force: true });
    }
    cacheLibraryState(nextState);
    return nextState;
  });
}

export async function writeLibrarySessionSettings(session: SessionSettings): Promise<LibraryState> {
  return enqueueOperation(async () => {
    if (!cachedLibraryState && getLibraryDatabase()?.isInitialized()) {
      const runtime = await readLibraryRuntimeState();
      await writeLibraryRuntimeValues(runtime?.selectedSource ?? null, session);
      return emptyLibraryState();
    }
    const current = await loadLibraryState();
    const nextState = {
      ...current,
      settings: { ...current.settings, session },
    };
    await writeLibraryRuntimeState(nextState);
    cacheLibraryState(nextState);
    return nextState;
  });
}

export async function writeLibraryTrackAnalysis(
  trackId: string,
  bpm: number,
): Promise<LibraryState> {
  return enqueueOperation(async () => {
    const database = getLibraryDatabase();
    if (!cachedLibraryState && database?.isInitialized() && database.getTracksByIds) {
      const rows = await database.getTracksByIds([trackId]);
      if (rows.length === 0) return emptyLibraryState();
      const track = JSON.parse(rows[0]) as LibraryTrack;
      const updated: LibraryTrack = { ...track, bpm, bpmSource: "analysis" as const };
      await database.applyPatch({ upserts: encodeTracks([[trackId, updated]]) });
      return emptyLibraryState();
    }
    const current = await loadLibraryState();
    const track = current.tracks[trackId];
    if (!track) return current;

    const nextState = {
      ...current,
      tracks: {
        ...current.tracks,
        [trackId]: {
          ...track,
          bpm,
          bpmSource: "analysis" as const,
        },
      },
    };
    if (database) {
      await database.applyPatch({ upserts: encodeTracks([[trackId, nextState.tracks[trackId]]]) });
    } else {
      await appendTrackAnalysis({ trackId, bpm });
    }
    cacheLibraryState(nextState);
    return nextState;
  });
}

export async function writeLibrarySelectedSource(
  selectedSource: SelectedSource | null,
): Promise<LibraryState> {
  return enqueueOperation(async () => {
    if (!cachedLibraryState && getLibraryDatabase()?.isInitialized()) {
      const runtime = await readLibraryRuntimeState();
      await writeLibraryRuntimeValues(
        selectedSource,
        runtime?.session ?? defaultAppSettings().session,
      );
      return emptyLibraryState();
    }
    const current = await loadLibraryState();
    const nextState = { ...current, selectedSource };
    await writeLibraryRuntimeState(nextState);
    cacheLibraryState(nextState);
    return nextState;
  });
}

function enqueueOperation<T>(operation: () => Promise<T>): Promise<T> {
  const result = operationQueue.then(operation, operation);
  operationQueue = result.then(
    () => undefined,
    () => undefined,
  );
  return result;
}

function cacheLibraryState(state: LibraryState): void {
  cachedLibraryState = state;
  cachedLibraryFilePath = libraryPath();
}

export function resetLibraryStoreCache(): void {
  cachedLibraryState = null;
  cachedLibraryFilePath = "";
  libraryDatabase?.close();
  libraryDatabase = undefined;
  libraryDatabaseFilePath = "";
}

/** Ensures the SQLite database has been initialized (migrating library.json once if needed). */
async function ensureQueryDatabase(): Promise<NativeLibraryDatabase | null> {
  await operationQueue.catch(() => undefined);
  const database = getLibraryDatabase();
  if (!database) return null;
  if (!database.isInitialized()) {
    await loadLibraryState();
  }
  return getLibraryDatabase();
}

export async function queryLibraryTracks(
  query: NativeTrackQuery,
): Promise<NativeTrackPage<LibraryTrack> | null> {
  const database = await ensureQueryDatabase();
  if (!database?.queryTracks) return null;
  const page = await database.queryTracks(query);
  return {
    total: page.total,
    totalDuration: page.totalDuration,
    tracks: page.tracks.map((raw) => JSON.parse(raw) as LibraryTrack),
  };
}

export async function queryLibraryTrackIds(query: NativeTrackQuery): Promise<string[] | null> {
  const database = await ensureQueryDatabase();
  if (!database?.queryTrackIds) return null;
  return database.queryTrackIds(query);
}

export async function getLibraryTracksByIds(ids: string[]): Promise<LibraryTrack[] | null> {
  const database = await ensureQueryDatabase();
  if (!database?.getTracksByIds) return null;
  const rows = await database.getTracksByIds(ids);
  return rows.map((raw) => JSON.parse(raw) as LibraryTrack);
}

export async function listLibraryArtists(
  search?: string,
  offset = 0,
  limit = 200,
): Promise<NativeArtistPage | null> {
  const database = await ensureQueryDatabase();
  if (!database?.listArtists) return null;
  return database.listArtists(search ?? null, offset, limit);
}

export async function listLibraryAlbums(
  search?: string,
  offset = 0,
  limit = 200,
): Promise<NativeAlbumPage | null> {
  const database = await ensureQueryDatabase();
  if (!database?.listAlbums) return null;
  return database.listAlbums(search ?? null, offset, limit);
}

export async function getLibrarySummary(): Promise<NativeLibrarySummary | null> {
  const database = await ensureQueryDatabase();
  if (!database?.librarySummary) return null;
  return database.librarySummary();
}

export async function queryLibraryTrackIndex(
  query: NativeTrackQuery,
  trackId: string,
): Promise<number | null> {
  const database = await ensureQueryDatabase();
  if (!database?.queryTrackIndex) return null;
  return database.queryTrackIndex(query, trackId);
}

export async function countSmartPlaylistDraft(
  match: "all" | "any",
  rules: SmartPlaylistRule[],
  nowMs?: number,
): Promise<number | null> {
  const database = await ensureQueryDatabase();
  if (!database?.countSmartPlaylistDraft) return null;
  return database.countSmartPlaylistDraft(match, JSON.stringify(rules), nowMs);
}

export async function getLibraryFolderTrees(): Promise<NativeFolderTreeNode[] | null> {
  const database = await ensureQueryDatabase();
  if (!database?.getFolderTreesJson) return null;
  const raw = await database.getFolderTreesJson();
  return JSON.parse(raw) as NativeFolderTreeNode[];
}

export async function findLibraryDuplicates(): Promise<LibraryTrack[][] | null> {
  const database = await ensureQueryDatabase();
  if (!database?.findDuplicateGroups) return null;
  const groups = await database.findDuplicateGroups();
  return groups.map((group) => group.map((raw) => JSON.parse(raw) as LibraryTrack));
}

/**
 * Loads only the library shell (folders, playlists, tags, settings, summary, folder trees, and
 * just the active/queued tracks) without parsing the full track table into memory. Returns null
 * when SQLite is unavailable so the renderer falls back to `readLibraryState`.
 */
export async function readLibraryShellState(): Promise<NativeLibraryShell<LibraryState> | null> {
  await operationQueue.catch(() => undefined);
  const database = getLibraryDatabase();
  if (!database?.loadShellJson || !database.librarySummary || !database.getTracksByIds) {
    return null;
  }
  const analysisEntries = await readTrackAnalysisJournal();
  if (!database.isInitialized() || analysisEntries.length > 0) {
    // One-time migration from library.json or folding a legacy journal.
    await loadLibraryState();
    // Release full cachedLibraryState so subsequent patches stay on the fast SQLite path.
    cachedLibraryState = null;
  }
  const db = getLibraryDatabase();
  if (!db?.loadShellJson || !db.librarySummary || !db.getTracksByIds) return null;

  const [shellRaw, runtimeState, summary, folderTreesRaw] = await Promise.all([
    db.loadShellJson(),
    readLibraryRuntimeState(),
    db.librarySummary(),
    db.getFolderTreesJson ? db.getFolderTreesJson() : Promise.resolve("[]"),
  ]);
  const parsed = await normalizeLibraryState(JSON.parse(shellRaw) as Partial<LibraryState>);
  const state: LibraryState = runtimeState
    ? {
        ...parsed,
        selectedSource: runtimeState.selectedSource,
        settings: { ...parsed.settings, session: runtimeState.session },
      }
    : parsed;
  if (!state.settings.library.showSubfolders && state.selectedSource?.type === "folder") {
    state.selectedSource = { type: "folder", id: state.selectedSource.id };
  }

  // Hydrate only the active track and queued tracks so startup playback/queue work immediately.
  const hydrateIds = new Set<string>();
  const { session } = state.settings;
  if (session.activeTrackId) hydrateIds.add(session.activeTrackId);
  for (const item of session.queue.items) hydrateIds.add(item.trackId);
  for (const item of session.queue.shuffledItems) hydrateIds.add(item.trackId);
  if (hydrateIds.size > 0) {
    const rows = await db.getTracksByIds(Array.from(hydrateIds));
    const tracks: Record<string, LibraryTrack> = {};
    for (const raw of rows) {
      const track = JSON.parse(raw) as LibraryTrack;
      tracks[track.id] = track;
    }
    state.tracks = tracks;
  }

  return {
    state,
    summary,
    folderTrees: JSON.parse(folderTreesRaw) as NativeFolderTreeNode[],
  };
}

async function writeLibraryStateFile(state: LibraryState): Promise<void> {
  const database = getLibraryDatabase();
  if (database) {
    await database.applyPatch(fullDatabasePatch(state));
    return;
  }
  await writeLibraryJsonFile(state);
}

async function writeLibraryJsonFile(state: LibraryState): Promise<void> {
  const filePath = libraryPath();
  const backupPath = libraryBackupPath();
  const tempPath = `${filePath}.tmp-${process.pid}-${Date.now()}`;
  const content = `${JSON.stringify(state)}\n`;

  await mkdir(dirname(filePath), { recursive: true });
  await writeBackupIfPrimaryIsValid(filePath, backupPath);

  try {
    await writeFile(tempPath, content, "utf8");
    await rename(tempPath, filePath);
  } catch (error) {
    await rm(tempPath, { force: true }).catch(() => undefined);
    throw error;
  }
}

async function writeLibraryRuntimeState(state: LibraryState): Promise<void> {
  await writeLibraryRuntimeValues(state.selectedSource, state.settings.session);
}

async function writeLibraryRuntimeValues(
  selectedSource: SelectedSource | null,
  session: SessionSettings,
): Promise<void> {
  const filePath = libraryRuntimePath();
  const tempPath = `${filePath}.tmp-${process.pid}-${Date.now()}`;
  const runtime: LibraryRuntimeState = { selectedSource, session };

  await mkdir(dirname(filePath), { recursive: true });
  try {
    await writeFile(tempPath, `${JSON.stringify(runtime)}\n`, "utf8");
    await rename(tempPath, filePath);
  } catch (error) {
    await rm(tempPath, { force: true }).catch(() => undefined);
    throw error;
  }
}

async function readLibraryRuntimeState(): Promise<LibraryRuntimeState | null> {
  try {
    const parsed = JSON.parse(await readFile(libraryRuntimePath(), "utf8")) as LibraryRuntimeState;
    if (!parsed || typeof parsed !== "object" || !parsed.session) return null;
    const settings = normalizeSettings({ session: parsed.session });
    return {
      selectedSource: parsed.selectedSource || null,
      session: settings.session,
    };
  } catch {
    return null;
  }
}

async function appendTrackAnalysis(entry: TrackAnalysisJournalEntry): Promise<void> {
  const filePath = trackAnalysisJournalPath();
  await mkdir(dirname(filePath), { recursive: true });
  await appendFile(filePath, `${JSON.stringify(entry)}\n`, "utf8");
}

async function readTrackAnalysisJournal(): Promise<TrackAnalysisJournalEntry[]> {
  try {
    return (await readFile(trackAnalysisJournalPath(), "utf8"))
      .split("\n")
      .filter(Boolean)
      .flatMap((line) => {
        try {
          const entry = JSON.parse(line) as TrackAnalysisJournalEntry;
          return entry.trackId && Number.isFinite(entry.bpm) && entry.bpm > 0 ? [entry] : [];
        } catch {
          return [];
        }
      });
  } catch {
    return [];
  }
}

function applyTrackAnalysisJournal(
  state: LibraryState,
  entries: TrackAnalysisJournalEntry[],
): LibraryState {
  if (entries.length === 0) return state;

  let tracks = state.tracks;
  for (const entry of entries) {
    const track = tracks[entry.trackId];
    if (!track) continue;
    if (tracks === state.tracks) tracks = { ...state.tracks };
    tracks[entry.trackId] = { ...track, bpm: entry.bpm, bpmSource: "analysis" };
  }
  return tracks === state.tracks ? state : { ...state, tracks };
}

function preserveAnalyzedTrack(
  track: LibraryTrack,
  current: LibraryTrack | undefined,
): LibraryTrack {
  if (track.bpm || !current?.bpm || current.bpmSource !== "analysis") return track;
  return { ...track, bpm: current.bpm, bpmSource: "analysis" };
}

function stripTrackArtwork(track: LibraryTrack): LibraryTrack {
  if (!track.artwork?.dataUrl) return track;
  return {
    ...track,
    artwork: track.artwork.src
      ? { mimeType: track.artwork.mimeType, src: track.artwork.src }
      : undefined,
  };
}

function preserveAnalyzedTrackState(state: LibraryState, current: LibraryState): LibraryState {
  let tracks = state.tracks;

  for (const [trackId, track] of Object.entries(state.tracks)) {
    const currentTrack = current.tracks[trackId];
    if (track.bpm || !currentTrack?.bpm || currentTrack.bpmSource !== "analysis") continue;
    if (tracks === state.tracks) tracks = { ...state.tracks };
    tracks[trackId] = { ...track, bpm: currentTrack.bpm, bpmSource: "analysis" };
  }

  return tracks === state.tracks ? state : { ...state, tracks };
}

async function writeBackupIfPrimaryIsValid(filePath: string, backupPath: string): Promise<void> {
  try {
    const raw = await readFile(filePath, "utf8");
    JSON.parse(raw);
    await writeFile(backupPath, raw, "utf8");
  } catch (error) {
    if (isMissingFileError(error) || error instanceof SyntaxError) return;
    throw error;
  }
}

function isMissingFileError(error: unknown): boolean {
  return (
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    (error as { code?: string }).code === "ENOENT"
  );
}

export async function normalizeLibraryState(state: Partial<LibraryState>): Promise<LibraryState> {
  const settings = normalizeSettings(state.settings);
  return materializeStoredArtwork({
    ...emptyLibraryState(),
    ...state,
    tags: state.tags || [],
    favoriteTrackIds: state.favoriteTrackIds || [],
    trackMarkers: state.trackMarkers || {},
    smartPlaylists: state.smartPlaylists || [],
    trackKeys: state.trackKeys || {},
    settings,
  });
}

export function normalizeSettings(
  settings: Partial<AppSettings> | Partial<LibrarySettings> | undefined,
): AppSettings {
  const defaults = defaultAppSettings();
  if (!settings) return defaults;

  if ("general" in settings || "library" in settings || "playback" in settings || "session" in settings) {
    const grouped = settings as Partial<AppSettings>;
    return {
      general: { ...defaults.general, ...(grouped.general || {}) },
      library: { ...defaults.library, ...(grouped.library || {}) },
      playback: { ...defaults.playback, ...(grouped.playback || {}) },
      appearance: { ...defaults.appearance, ...(grouped.appearance || {}) },
      telemetry: { ...defaults.telemetry, ...(grouped.telemetry || {}) },
      lastfm: { ...defaults.lastfm, ...(grouped.lastfm || {}) },
      soundcloud: { ...defaults.soundcloud, ...(grouped.soundcloud || {}) },
      discord: { ...defaults.discord, ...(grouped.discord || {}) },
      session: {
        ...defaults.session,
        ...(grouped.session || {}),
        sidebarGroupOrder: grouped.session?.sidebarGroupOrder || defaults.session.sidebarGroupOrder,
        trackList: normalizeTrackListSettings(grouped.session?.trackList),
        queue: {
          ...defaults.session.queue,
          ...(grouped.session?.queue || {}),
          items: grouped.session?.queue?.items || [],
          shuffledItems: grouped.session?.queue?.shuffledItems || [],
          activeItemId: grouped.session?.queue?.activeItemId || null,
          source: grouped.session?.queue?.source || null,
          panelOpen: grouped.session?.queue?.panelOpen || false,
        },
      },
    };
  }

  return {
    ...defaults,
    library: {
      ...defaultLibrarySettings(),
      ...(settings as Partial<LibrarySettings>),
    },
  };
}

function stripEmbeddedArtwork(state: LibraryState): LibraryState {
  let changed = false;
  const tracks: LibraryState["tracks"] = {};

  for (const [trackId, track] of Object.entries(state.tracks)) {
    if (!track.artwork?.dataUrl) {
      tracks[trackId] = track;
      continue;
    }

    changed = true;
    tracks[trackId] = {
      ...track,
      artwork: track.artwork.src
        ? { mimeType: track.artwork.mimeType, src: track.artwork.src }
        : undefined,
    };
  }

  return changed ? { ...state, tracks } : state;
}
