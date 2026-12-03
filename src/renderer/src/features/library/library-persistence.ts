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

/**
 * Describes what changed between two library states. Library updates are immutable, so an
 * unchanged track keeps its object identity and the comparison never looks inside it.
 */
export function diffLibraryState(
  previous: LibraryState,
  next: LibraryState,
): LibraryStatePatch | null {
  const patch: LibraryStatePatch = {};
  let changed = false;

  if (previous.tracks !== next.tracks) {
    const upserts: Record<string, LibraryTrack> = {};
    const deletes: string[] = [];
    let trackChanges = 0;
    for (const [trackId, track] of Object.entries(next.tracks)) {
      if (previous.tracks[trackId] !== track) {
        upserts[trackId] = track;
        trackChanges += 1;
      }
    }
    for (const trackId of Object.keys(previous.tracks)) {
      if (!(trackId in next.tracks)) {
        deletes.push(trackId);
        trackChanges += 1;
      }
    }
    if (trackChanges > 0) {
      patch.tracks = { upserts, deletes };
      changed = true;
    }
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
 * and any save after a failure, sends the full state.
 */
export function createLibrarySaver(getApi: () => SaveApi) {
  let saved: LibraryState | null = null;

  return {
    /** Records a state the main process already holds (loaded or imported from it). */
    markSaved(state: LibraryState) {
      saved = state;
    },
    async save(next: LibraryState): Promise<void> {
      const previous = saved;
      saved = next;
      const api = getApi();
      try {
        if (!previous || !api.saveLibraryPatch) {
          await api.saveLibraryState(next);
          return;
        }
        const patch = diffLibraryState(previous, next);
        if (patch) await api.saveLibraryPatch(patch);
      } catch (error) {
        // The main process may hold an older state now; resend everything next time.
        saved = null;
        throw error;
      }
    },
  };
}

export type LibrarySaver = ReturnType<typeof createLibrarySaver>;
