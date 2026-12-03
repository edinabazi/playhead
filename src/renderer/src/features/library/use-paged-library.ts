import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { LibraryTrack, SelectedSource } from "../../../../shared/library";
import type {
  NativeAlbumSummary,
  NativeArtistSummary,
  NativeTrackQuery,
} from "../../../../shared/native";
import type { TrackListSort } from "../../../../shared/track-list";
import type { LibraryAlbum, LibraryArtist } from "./library-model";

const PAGE_SIZE = 200;
const MAX_CACHED_PAGES = 8;

export function sourceToTrackQuery(
  source: SelectedSource | null,
  sort: TrackListSort | null,
  showSubfolders: boolean,
): NativeTrackQuery | null {
  if (!source) return null;
  if (
    source.type === "soundcloud" ||
    source.type === "library-artists" ||
    source.type === "library-albums"
  ) {
    return null;
  }
  const query: NativeTrackQuery = {
    sourceType: source.type,
    ...(source.id ? { sourceId: source.id } : {}),
    ...(sort ? { sortColumn: sort.column, sortDirection: sort.direction } : {}),
  };
  if (source.type === "folder" && source.path) {
    query.subfolderPath = source.path;
    query.includeSubfolders = !showSubfolders;
  }
  return query;
}

export function artistSummaryToLibraryArtist(item: NativeArtistSummary): LibraryArtist {
  const sources =
    item.artworkSrcs && item.artworkSrcs.length > 0
      ? item.artworkSrcs
      : item.artworkSrc
        ? [item.artworkSrc]
        : [];
  return {
    id: item.id,
    name: item.name,
    artworkSet: sources.map((src) => ({ mimeType: "image/png", src })),
    trackIds: [],
    trackCount: item.trackCount,
  };
}

export function albumSummaryToLibraryAlbum(item: NativeAlbumSummary): LibraryAlbum {
  return {
    id: item.id,
    title: item.title,
    artist: item.artist,
    artwork: item.artworkSrc ? { mimeType: "image/png", src: item.artworkSrc } : undefined,
    trackIds: [],
    trackCount: item.trackCount,
    year: item.year ?? undefined,
  };
}

function prunePages<T>(cache: Map<number, T[]>, keepPage: number): Map<number, T[]> {
  if (cache.size <= MAX_CACHED_PAGES) return cache;
  const next = new Map(cache);
  for (const key of next.keys()) {
    if (next.size <= MAX_CACHED_PAGES) break;
    if (key !== keepPage) next.delete(key);
  }
  return next;
}

export type PagedTrackListState = {
  totalCount: number;
  totalDuration: number;
  isLoading: boolean;
  getTrack: (index: number) => LibraryTrack | undefined;
  ensureRange: (startIndex: number, endIndex: number) => void;
  loadedTracks: LibraryTrack[];
  loadedTracksById: Record<string, LibraryTrack>;
  resolveTrackIndex: (trackId: string) => Promise<number | null>;
  resolveAllTrackIds: () => Promise<string[]>;
};

export function usePagedTrackList({
  enabled,
  query,
  trackKeys,
  revision,
}: {
  enabled: boolean;
  query: NativeTrackQuery | null;
  trackKeys: Record<string, string> | undefined;
  revision: number;
}): PagedTrackListState {
  const queryKey = useMemo(() => (enabled && query ? JSON.stringify(query) : ""), [enabled, query]);
  const [state, setState] = useState<{
    key: string;
    revision: number;
    totalCount: number;
    totalDuration: number;
    pages: Map<number, LibraryTrack[]>;
    loadedInitial: boolean;
  }>({
    key: "",
    revision: -1,
    totalCount: 0,
    totalDuration: 0,
    pages: new Map(),
    loadedInitial: false,
  });

  const inFlightRef = useRef<Set<string>>(new Set());
  const activeKeyRef = useRef("");
  const activeRevisionRef = useRef(revision);
  activeKeyRef.current = queryKey;
  activeRevisionRef.current = revision;

  const fetchPage = useCallback(
    (pageIndex: number) => {
      if (!enabled || !query || !queryKey) return;
      const api = window.playhead?.queryLibraryTracks;
      if (!api) return;
      const requestId = `${queryKey}|${revision}|${pageIndex}`;
      if (inFlightRef.current.has(requestId)) return;
      inFlightRef.current.add(requestId);
      const expectedKey = queryKey;
      const expectedRevision = revision;

      const skipCount = pageIndex > 0;
      void api({ ...query, offset: pageIndex * PAGE_SIZE, limit: PAGE_SIZE, skipCount })
        .then((result) => {
          if (
            !result ||
            activeKeyRef.current !== expectedKey ||
            activeRevisionRef.current !== expectedRevision
          ) {
            return;
          }
          setState((prev) => {
            const sameScope = prev.key === expectedKey && prev.revision === expectedRevision;
            const nextPages = sameScope ? new Map(prev.pages) : new Map<number, LibraryTrack[]>();
            // Refresh LRU order by re-inserting at the end.
            nextPages.delete(pageIndex);
            nextPages.set(pageIndex, result.tracks);
            return {
              key: expectedKey,
              revision: expectedRevision,
              totalCount: skipCount && sameScope ? prev.totalCount : result.total,
              totalDuration: skipCount && sameScope ? prev.totalDuration : result.totalDuration,
              pages: prunePages(nextPages, pageIndex),
              loadedInitial: true,
            };
          });
        })
        .catch((error) => {
          console.warn("Paged track query failed", error);
        })
        .finally(() => {
          inFlightRef.current.delete(requestId);
        });
    },
    [enabled, query, queryKey, revision],
  );

  useEffect(() => {
    inFlightRef.current.clear();
    if (!enabled || !query || !queryKey) return;
    fetchPage(0);
  }, [enabled, fetchPage, query, queryKey, revision]);

  const ensureRange = useCallback(
    (startIndex: number, endIndex: number) => {
      if (!enabled || !queryKey || endIndex < startIndex) return;
      const firstPage = Math.max(0, Math.floor(startIndex / PAGE_SIZE));
      const lastPage = Math.max(firstPage, Math.floor(endIndex / PAGE_SIZE));
      const sameScope = state.key === queryKey && state.revision === revision;
      for (let p = firstPage; p <= lastPage; p += 1) {
        if (!sameScope || !state.pages.has(p)) {
          fetchPage(p);
        }
      }
    },
    [enabled, fetchPage, queryKey, revision, state.key, state.pages, state.revision],
  );

  const activePages = useMemo(
    () => (state.key === queryKey ? state.pages : new Map<number, LibraryTrack[]>()),
    [queryKey, state.key, state.pages],
  );

  const getTrack = useCallback(
    (index: number): LibraryTrack | undefined => {
      const pageIndex = Math.floor(index / PAGE_SIZE);
      const row = activePages.get(pageIndex)?.[index % PAGE_SIZE];
      if (!row) return undefined;
      const key = trackKeys?.[row.id];
      return key && row.musicalKey !== key ? { ...row, musicalKey: key } : row;
    },
    [activePages, trackKeys],
  );

  const loadedTracks = useMemo(() => {
    const orderedPages = Array.from(activePages.entries()).sort(([a], [b]) => a - b);
    const list: LibraryTrack[] = [];
    for (const [, page] of orderedPages) {
      for (const row of page) {
        const key = trackKeys?.[row.id];
        list.push(key && row.musicalKey !== key ? { ...row, musicalKey: key } : row);
      }
    }
    return list;
  }, [activePages, trackKeys]);

  const loadedTracksById = useMemo(
    () => Object.fromEntries(loadedTracks.map((track) => [track.id, track])),
    [loadedTracks],
  );

  const resolveTrackIndex = useCallback(
    async (trackId: string): Promise<number | null> => {
      if (!enabled || !query) return null;
      for (const [pageIndex, page] of activePages.entries()) {
        const offset = page.findIndex((item) => item.id === trackId);
        if (offset >= 0) return pageIndex * PAGE_SIZE + offset;
      }
      const api = window.playhead?.queryLibraryTrackIndex;
      if (!api) return null;
      return api(query, trackId);
    },
    [activePages, enabled, query],
  );

  const resolveAllTrackIds = useCallback(async (): Promise<string[]> => {
    if (!enabled || !query) return [];
    const api = window.playhead?.queryLibraryTrackIds;
    if (!api) return [];
    return (await api(query)) ?? [];
  }, [enabled, query]);

  const sameKey = state.key === queryKey;
  return {
    totalCount: sameKey ? state.totalCount : 0,
    totalDuration: sameKey ? state.totalDuration : 0,
    isLoading: Boolean(enabled && queryKey && (!sameKey || !state.loadedInitial)),
    getTrack,
    ensureRange,
    loadedTracks,
    loadedTracksById,
    resolveTrackIndex,
    resolveAllTrackIds,
  };
}

export function usePagedCollection<T>({
  enabled,
  revision,
  fetchPageFn,
}: {
  enabled: boolean;
  revision: number;
  fetchPageFn: (offset: number, limit: number) => Promise<{ total: number; items: T[] } | null>;
}) {
  const [state, setState] = useState<{
    revision: number;
    totalCount: number;
    pages: Map<number, T[]>;
  }>({ revision: -1, totalCount: 0, pages: new Map() });
  const inFlightRef = useRef<Set<string>>(new Set());
  const revRef = useRef(revision);
  revRef.current = revision;

  const fetchPage = useCallback(
    (pageIndex: number) => {
      if (!enabled) return;
      const reqId = `${revision}|${pageIndex}`;
      if (inFlightRef.current.has(reqId)) return;
      inFlightRef.current.add(reqId);
      const expectedRev = revision;
      void fetchPageFn(pageIndex * PAGE_SIZE, PAGE_SIZE)
        .then((result) => {
          if (!result || revRef.current !== expectedRev) return;
          setState((prev) => {
            const nextPages =
              prev.revision === expectedRev ? new Map(prev.pages) : new Map<number, T[]>();
            nextPages.delete(pageIndex);
            nextPages.set(pageIndex, result.items);
            return {
              revision: expectedRev,
              totalCount: result.total,
              pages: prunePages(nextPages, pageIndex),
            };
          });
        })
        .catch(() => undefined)
        .finally(() => {
          inFlightRef.current.delete(reqId);
        });
    },
    [enabled, fetchPageFn, revision],
  );

  useEffect(() => {
    inFlightRef.current.clear();
    if (!enabled) return;
    fetchPage(0);
  }, [enabled, fetchPage, revision]);

  const ensureRange = useCallback(
    (startIndex: number, endIndex: number) => {
      if (!enabled || endIndex < startIndex) return;
      const firstPage = Math.max(0, Math.floor(startIndex / PAGE_SIZE));
      const lastPage = Math.max(firstPage, Math.floor(endIndex / PAGE_SIZE));
      for (let p = firstPage; p <= lastPage; p += 1) {
        if (state.revision !== revision || !state.pages.has(p)) {
          fetchPage(p);
        }
      }
    },
    [enabled, fetchPage, revision, state.pages, state.revision],
  );

  const getItem = useCallback(
    (index: number): T | undefined => {
      const pageIndex = Math.floor(index / PAGE_SIZE);
      return state.pages.get(pageIndex)?.[index % PAGE_SIZE];
    },
    [state.pages],
  );

  const loadedItems = useMemo(() => {
    const ordered = Array.from(state.pages.entries()).sort(([a], [b]) => a - b);
    return ordered.flatMap(([, items]) => items);
  }, [state.pages]);

  return {
    totalCount: state.totalCount,
    getItem,
    ensureRange,
    loadedItems,
  };
}
