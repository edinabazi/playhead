import { memo } from "react";
import { AnimatePresence, motion } from "framer-motion";
import type { TrackColumnId } from "../../../../shared/track-list";
import { formatTrackColumn, trackColumns } from "./track-columns";
import { NowPlayingBars } from "@/features/player/NowPlayingBars";
import type { MenuAnchorPoint } from "@/lib/menu-position";
import type { LibraryPlaylist, LibraryTag, LibraryTrack } from "../../../../shared/library";
import { FavoriteHeartButton } from "./FavoriteHeartButton";
import { TrackArtwork } from "./TrackArtwork";
import { TrackCell } from "./TrackCell";
import { TrackRowMenu } from "./TrackRowMenu";

type TrackListRowProps = {
  track: LibraryTrack;
  columns: TrackColumnId[];
  gridTemplateColumns: string;
  index: number;
  activeTrackId: string | null;
  isPlaying: boolean;
  selected: boolean;
  dragging: boolean;
  favorite: boolean;
  selectedTracks: LibraryTrack[];
  selectedPlaylist: LibraryPlaylist | null;
  canRemoveFromPlaylist?: boolean;
  selectedTag: LibraryTag | null;
  playlists: LibraryPlaylist[];
  tags: LibraryTag[];
  menuOpen: boolean;
  menuAnchorPoint: MenuAnchorPoint | null;
  menuIcon: React.ComponentType<{ size?: number; strokeWidth?: number; className?: string }>;
  artworkFallbackIcon: React.ComponentType<{
    size?: number;
    strokeWidth?: number;
    className?: string;
  }>;
  onSelect: (track: LibraryTrack, event?: React.MouseEvent<HTMLDivElement>) => void;
  onPlay: (track: LibraryTrack) => void;
  onContextMenu: (track: LibraryTrack, point: MenuAnchorPoint) => void;
  onKeyPlay: (track: LibraryTrack) => void;
  onDragStart: (track: LibraryTrack, event: React.DragEvent<HTMLDivElement>) => void;
  onDragEnd: () => void;
  onDragOver: React.DragEventHandler<HTMLDivElement>;
  onDragLeave: React.DragEventHandler<HTMLDivElement>;
  onDrop: React.DragEventHandler<HTMLDivElement>;
  onToggleFavorite: (track: LibraryTrack) => void;
  onMenuOpenChange: (open: boolean, point: MenuAnchorPoint | null) => void;
  onAddToPlaylist: (track: LibraryTrack, playlist: LibraryPlaylist) => void;
  onAddTracksToPlaylist: (tracks: LibraryTrack[], playlist: LibraryPlaylist) => void;
  onCreatePlaylist: (tracks: LibraryTrack[]) => void;
  onCreateSoundCloudPlaylist?: (tracks: LibraryTrack[]) => void;
  onQueueTracks?: (tracks: LibraryTrack[], position: "next" | "later") => void;
  onAddTracksToTag: (tracks: LibraryTrack[], tag: LibraryTag) => void;
  onCreateTag: (tracks: LibraryTrack[]) => void;
  onRemoveFromPlaylist: (trackIds: string[]) => void;
  onRemoveFromTag: (trackIds: string[]) => void;
  onShowInFolder: (track: LibraryTrack) => void;
  onShowMetadata: (track: LibraryTrack) => void;
  onViewArtist?: (track: LibraryTrack) => void;
  onViewAlbum?: (track: LibraryTrack) => void;
};

export const TrackListRow = memo(
  function TrackListRow({
    track,
    columns,
    gridTemplateColumns,
    index,
    activeTrackId,
    isPlaying,
    selected,
    dragging,
    favorite,
    selectedTracks,
    selectedPlaylist,
    canRemoveFromPlaylist,
    selectedTag,
    playlists,
    tags,
    menuOpen,
    menuAnchorPoint,
    menuIcon,
    artworkFallbackIcon,
    onSelect,
    onPlay,
    onContextMenu,
    onKeyPlay,
    onDragStart,
    onDragEnd,
    onDragOver,
    onDragLeave,
    onDrop,
    onToggleFavorite,
    onMenuOpenChange,
    onAddToPlaylist,
    onAddTracksToPlaylist,
    onCreatePlaylist,
    onCreateSoundCloudPlaylist,
    onQueueTracks,
    onAddTracksToTag,
    onCreateTag,
    onRemoveFromPlaylist,
    onRemoveFromTag,
    onShowInFolder,
    onShowMetadata,
    onViewArtist,
    onViewAlbum,
  }: TrackListRowProps) {
    const isRemoteTrack = track.source === "soundcloud";
    const active = activeTrackId === track.id;
    return (
      <TrackCell
        role="row"
        className="!grid gap-2"
        style={{ gridTemplateColumns }}
        draggable
        trackId={track.id}
        selected={selected}
        dragging={dragging}
        onClick={(event) => onSelect(track, event)}
        onDoubleClick={() => onPlay(track)}
        onContextMenu={(event) => {
          event.preventDefault();
          onContextMenu(track, { x: event.clientX, y: event.clientY, align: "left" });
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter") onKeyPlay(track);
        }}
        onDragStart={(event) => onDragStart(track, event)}
        onDragEnd={onDragEnd}
        onDragOver={onDragOver}
        onDragLeave={onDragLeave}
        onDrop={onDrop}
      >
        <div role="cell">
          <TrackNumberOrIndicator index={index} active={active} isPlaying={isPlaying} />
        </div>
        {columns.map((column) =>
          column === "title" ? (
            <div key={column} role="cell" className="flex min-w-0 items-center gap-3">
              <TrackArtwork track={track} fallbackIcon={artworkFallbackIcon} />
              <div className="min-w-0">
                <p
                  className="truncate text-[14px] font-semibold leading-[1.18]"
                  title={track.title}
                >
                  {track.title}
                </p>
                {!columns.includes("artist") && (
                  <p
                    className="mt-0.5 truncate text-[13px] font-medium leading-[1.25] text-muted-foreground"
                    title={track.artist}
                  >
                    {track.artist}
                  </p>
                )}
              </div>
            </div>
          ) : (
            <div
              key={column}
              role="cell"
              title={formatTrackColumn(track, column)}
              className={`min-w-0 truncate text-[13px] font-medium text-muted-foreground ${trackColumns[column].numeric ? "text-right tabular-nums" : ""}`}
            >
              {formatTrackColumn(track, column)}
            </div>
          ),
        )}
        <div
          role="cell"
          className="flex shrink-0 items-center justify-end gap-4 text-[13px] font-medium text-muted-foreground"
        >
          <FavoriteHeartButton
            active={favorite}
            tooltipSide="top"
            onClick={(event) => {
              event.stopPropagation();
              void onToggleFavorite(track);
            }}
          />
          <TrackRowMenu
            track={track}
            selectedTracks={selectedTracks}
            playlists={playlists}
            tags={tags}
            selectedPlaylist={selectedPlaylist}
            canRemoveFromPlaylist={canRemoveFromPlaylist}
            selectedTag={selectedTag}
            menuIcon={menuIcon}
            open={menuOpen}
            anchorPoint={menuAnchorPoint}
            onOpenChange={onMenuOpenChange}
            onAddToPlaylist={onAddToPlaylist}
            onAddTracksToPlaylist={onAddTracksToPlaylist}
            onCreatePlaylist={onCreatePlaylist}
            onCreateSoundCloudPlaylist={onCreateSoundCloudPlaylist}
            onQueueTracks={onQueueTracks}
            onAddTracksToTag={onAddTracksToTag}
            onCreateTag={onCreateTag}
            onRemoveFromPlaylist={onRemoveFromPlaylist}
            onRemoveFromTag={onRemoveFromTag}
            onShowInFolder={onShowInFolder}
            onShowMetadata={onShowMetadata}
            onViewArtist={onViewArtist}
            onViewAlbum={onViewAlbum}
            fileActionsEnabled={!isRemoteTrack}
          />
        </div>
      </TrackCell>
    );
  },
  (prev, next) => {
    const prevActive = prev.activeTrackId === prev.track.id;
    const nextActive = next.activeTrackId === next.track.id;
    if (
      prev.track !== next.track ||
      prev.index !== next.index ||
      prev.columns !== next.columns ||
      prev.gridTemplateColumns !== next.gridTemplateColumns ||
      prevActive !== nextActive ||
      (nextActive && prev.isPlaying !== next.isPlaying) ||
      prev.selected !== next.selected ||
      prev.dragging !== next.dragging ||
      prev.favorite !== next.favorite ||
      prev.menuOpen !== next.menuOpen
    ) {
      return false;
    }
    if (next.menuOpen) {
      return (
        prev.menuAnchorPoint === next.menuAnchorPoint &&
        prev.selectedTracks === next.selectedTracks &&
        prev.playlists === next.playlists &&
        prev.tags === next.tags &&
        prev.selectedPlaylist === next.selectedPlaylist &&
        prev.selectedTag === next.selectedTag &&
        prev.canRemoveFromPlaylist === next.canRemoveFromPlaylist
      );
    }
    return true;
  },
);

function TrackNumberOrIndicator({
  index,
  active,
  isPlaying,
}: {
  index: number;
  active: boolean;
  isPlaying: boolean;
}) {
  if (!active) {
    return (
      <div className="relative grid h-4 w-5 shrink-0 place-items-center font-mono text-[12px] font-medium tabular-nums text-muted-foreground">
        <span className="absolute inset-0 grid place-items-center">{index + 1}</span>
      </div>
    );
  }
  return (
    <div className="relative grid h-4 w-5 shrink-0 place-items-center font-mono text-[12px] font-medium tabular-nums text-muted-foreground">
      <AnimatePresence initial={false}>
        {isPlaying ? (
          <motion.span
            key="active-waveform"
            className="absolute inset-0 grid place-items-center"
            initial={{ opacity: 0, x: -3, filter: "blur(3px)" }}
            animate={{ opacity: 1, x: 0, filter: "blur(0px)" }}
            exit={{ opacity: 0, x: 3, filter: "blur(3px)" }}
            transition={{
              x: { type: "spring", stiffness: 520, damping: 36, mass: 0.72 },
              opacity: { duration: 0.14 },
              filter: { duration: 0.16 },
            }}
          >
            <ActiveTrackIndicator />
          </motion.span>
        ) : (
          <motion.span
            key="track-number"
            className="absolute inset-0 grid place-items-center"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ opacity: { duration: 0.14 } }}
          >
            {index + 1}
          </motion.span>
        )}
      </AnimatePresence>
    </div>
  );
}

function ActiveTrackIndicator() {
  return (
    <NowPlayingBars
      heights={[5, 10, 7, 13]}
      className="flex size-4 items-center justify-center gap-[1.5px] text-primary"
    />
  );
}
