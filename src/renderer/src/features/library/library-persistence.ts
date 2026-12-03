import type {
  LibraryState,
  LibraryStatePatch,
  LibraryTrack,
  PlayheadApi,
} from "../../../../shared/library";

type SaveApi = Pick<PlayheadApi, "saveLibraryState"> &
  Partial<Pick<PlayheadApi, "saveLibraryPatch">>;

const stateKeys = [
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

export type ExplicitTrackPatch = {
  upserts?: Record<string, LibraryTrack>;
  deletes?: string[];
};

/**
 * Describes what changed between two library states. Library updates are immutable, so an
 * unchanged track keeps its object identity and the comparison never looks inside it.
 *
 * When `paged` is true, `tracks` only holds a small hydrated cache rather than the whole library,
 * so missing keys are NEVER treated as deletions — deletions must be passed explicitly.
 */
export function diffLibraryState(
  previous: LibraryState,
  next: LibraryState,
  options: { paged?: boolean; explicitTracks?: ExplicitTrackPatch } = {},
): LibraryStatePatch | null {
  const patch: LibraryStatePatch = {};
  let changed = false;

  const upserts: Record<string, LibraryTrack> = { ...(options.explicitTracks?.upserts ?? {}) };
  const deletes: string[] = [...(options.explicitTracks?.deletes ?? [])];
  let trackChanges = Object.keys(upserts).length + deletes.length;

  if (previous.tracks !== next.tracks) {
    for (const [trackId, track] of Object.entries(next.tracks)) {
      if (previous.tracks[trackId] !== track) {
        upserts[trackId] = track;
        trackChanges += 1;
      }
    }
    if (!options.paged) {
      for (const trackId of Object.keys(previous.tracks)) {
        if (!(trackId in next.tracks)) {
          deletes.push(trackId);
          trackChanges += 1;
        }
      }
    }
  }
  if (trackChanges > 0) {
    patch.tracks = { upserts, deletes };
    changed = true;
  }

  for (const key of stateKeys) {
    if (previous[key] !== next[key]) {
      (patch as Record<string, unknown>)[key] = next[key];
      changed = true;
    }
  }
  return changed ? patch : null;
}

/**
 * Saves library states as patches against the last state the main process has. The first save,
 * and any save after a failure, sends the full state (in full mode). In paged mode, saves always
 * go through `saveLibraryPatch` so a partial track cache can never overwrite the database.
 */
export function createLibrarySaver(getApi: () => SaveApi) {
  let saved: LibraryState | null = null;
  let paged = false;

  return {
    /** Records a full state the main process already holds (loaded or imported from it). */
    markSaved(state: LibraryState) {
      saved = state;
      paged = false;
    },
    /** Records a shell state loaded in paged mode (tracks map is only a partial cache). */
    markShellSaved(state: LibraryState) {
      saved = state;
      paged = true;
    },
    isPaged() {
      return paged;
    },
    async save(next: LibraryState, explicitTracks?: ExplicitTrackPatch): Promise<void> {
      const previous = saved;
      saved = next;
      const api = getApi();
      try {
        if (paged && api.saveLibraryPatch) {
          if (!previous) {
            const statePatch: LibraryStatePatch = {};
            for (const key of stateKeys) {
              (statePatch as Record<string, unknown>)[key] = next[key];
            }
            if (explicitTracks) {
              statePatch.tracks = {
                upserts: explicitTracks.upserts ?? {},
                deletes: explicitTracks.deletes ?? [],
              };
            }
            await api.saveLibraryPatch(statePatch);
            return;
          }
          const patch = diffLibraryState(previous, next, { paged: true, explicitTracks });
          if (patch) await api.saveLibraryPatch(patch);
          return;
        }
        if (!previous || !api.saveLibraryPatch) {
          await api.saveLibraryState(next);
          return;
        }
        const patch = diffLibraryState(previous, next, { explicitTracks });
        if (patch) await api.saveLibraryPatch(patch);
      } catch (error) {
        // The main process may hold an older state now; resend state keys next time.
        saved = null;
        throw error;
      }
    },
  };
}

export type LibrarySaver = ReturnType<typeof createLibrarySaver>;
