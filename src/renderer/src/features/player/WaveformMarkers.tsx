import { useEffect, useRef, useState } from "react";
import { formatTime } from "@/lib/format";
import { useIcons } from "@/lib/icon-context";
import type { TrackMarker } from "../../../../shared/library";
import { markerColors, markerColorValue } from "./marker-colors";

const stopPointer = (event: React.PointerEvent) => event.stopPropagation();

/** User markers drawn as thin flags along the top of the waveform. */
export function WaveformMarkers({
  markers,
  duration,
  onSeek,
  onUpdate,
  onDelete,
}: {
  markers: TrackMarker[];
  duration: number;
  onSeek: (time: number) => void;
  onUpdate: (marker: TrackMarker, patch: Partial<Pick<TrackMarker, "label" | "color">>) => void;
  onDelete: (marker: TrackMarker) => void;
}) {
  const icons = useIcons();
  const [hoveredId, setHoveredId] = useState<string | null>(null);
  // Renaming happens in the bubble, so clicking the flag only ever seeks.
  const [editing, setEditing] = useState<{ id: string; label: string } | null>(null);
  // Enter and Escape both end editing by blurring; this tells the blur whether to save.
  const cancelEdit = useRef(false);
  const [pickingColorId, setPickingColorId] = useState<string | null>(null);
  // Hide after a short delay so the pointer can travel from the flag to the bubble.
  const hideTimer = useRef<number | null>(null);
  const show = (id: string) => {
    if (hideTimer.current !== null) window.clearTimeout(hideTimer.current);
    hideTimer.current = null;
    setHoveredId(id);
  };
  const scheduleHide = () => {
    if (hideTimer.current !== null) window.clearTimeout(hideTimer.current);
    hideTimer.current = window.setTimeout(() => setHoveredId(null), 250);
  };
  useEffect(
    () => () => {
      if (hideTimer.current !== null) window.clearTimeout(hideTimer.current);
    },
    [],
  );
  if (!duration) return null;

  const finishEditing = (marker: TrackMarker) => {
    const label = editing?.label.trim();
    const save = !cancelEdit.current;
    cancelEdit.current = false;
    setEditing(null);
    if (save && label && label !== marker.label) onUpdate(marker, { label });
  };

  return (
    <div className="pointer-events-none absolute inset-0 z-[3]">
      {markers.map((marker) => {
        const position = Math.min(1, marker.time / duration);
        const isEditing = editing?.id === marker.id;
        const isPickingColor = pickingColorId === marker.id;
        const open = hoveredId === marker.id || isEditing || isPickingColor;
        const color = markerColorValue(marker.color);
        return (
          <div
            key={marker.id}
            className="absolute inset-y-0"
            style={{ left: `${position * 100}%` }}
            onMouseEnter={() => show(marker.id)}
            onMouseLeave={() => {
              scheduleHide();
              setPickingColorId((current) => (current === marker.id ? null : current));
            }}
          >
            <span
              className="absolute inset-y-0 -left-px w-px opacity-70"
              style={{ backgroundColor: color }}
            />
            <button
              type="button"
              aria-label={`Jump to ${marker.label} at ${formatTime(marker.time)}`}
              className="no-drag pointer-events-auto absolute -left-[5px] top-0 h-3 w-[10px] rounded-b-[3px]"
              style={{ backgroundColor: color }}
              onPointerDown={stopPointer}
              onClick={(event) => {
                event.stopPropagation();
                onSeek(marker.time);
              }}
            />
            {open && (
              <div
                className={`pointer-events-auto absolute top-0 flex items-center gap-1.5 whitespace-nowrap rounded-[8px] border border-white/10 bg-[rgba(10,10,10,0.9)] py-1 pl-2 pr-1 text-[11px] leading-none ${
                  position > 0.75 ? "right-[3px]" : "left-[3px]"
                }`}
                onPointerDown={stopPointer}
                onClick={(event) => event.stopPropagation()}
              >
                <button
                  type="button"
                  aria-label={`Change colour of ${marker.label}`}
                  aria-expanded={isPickingColor}
                  title="Change colour"
                  className="no-drag grid size-4 place-items-center rounded-full hover:bg-white/10"
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => setPickingColorId(isPickingColor ? null : marker.id)}
                >
                  <span className="size-2.5 rounded-full" style={{ backgroundColor: color }} />
                </button>
                {isPickingColor ? (
                  <div
                    role="radiogroup"
                    aria-label="Marker colour"
                    className="flex items-center gap-1"
                  >
                    {markerColors.map((option) => {
                      const selected = (marker.color ?? "yellow") === option.id;
                      return (
                        <button
                          key={option.id}
                          type="button"
                          role="radio"
                          aria-checked={selected}
                          aria-label={option.label}
                          title={option.label}
                          className={`no-drag size-3.5 rounded-full transition-transform hover:scale-125 ${
                            selected ? "ring-2 ring-white/80 ring-offset-1 ring-offset-black" : ""
                          }`}
                          style={{ backgroundColor: option.value }}
                          onClick={() => {
                            setPickingColorId(null);
                            if (!selected) onUpdate(marker, { color: option.id });
                          }}
                        />
                      );
                    })}
                  </div>
                ) : isEditing ? (
                  <input
                    autoFocus
                    aria-label="Marker name"
                    value={editing.label}
                    maxLength={60}
                    size={Math.max(6, editing.label.length + 1)}
                    className="selectable no-drag -my-0.5 rounded-[4px] bg-white/10 px-1 py-0.5 font-semibold text-foreground outline-none ring-1 ring-primary/60"
                    onChange={(event) => setEditing({ id: marker.id, label: event.target.value })}
                    onBlur={() => finishEditing(marker)}
                    onKeyDown={(event) => {
                      // Keep typing out of the player's shortcuts (Space, M, arrows).
                      event.stopPropagation();
                      if (event.key === "Escape") cancelEdit.current = true;
                      if (event.key === "Enter" || event.key === "Escape") {
                        event.currentTarget.blur();
                      }
                    }}
                    onFocus={(event) => event.currentTarget.select()}
                  />
                ) : (
                  <button
                    type="button"
                    title="Click to rename"
                    aria-label={`Rename ${marker.label}`}
                    className="no-drag cursor-text rounded-[4px] font-semibold text-foreground hover:underline hover:decoration-white/40 hover:underline-offset-2"
                    onClick={() => setEditing({ id: marker.id, label: marker.label })}
                  >
                    {marker.label}
                  </button>
                )}
                {!isPickingColor && (
                  <span className="tabular-nums text-muted-foreground">
                    {formatTime(marker.time)}
                  </span>
                )}
                {!isPickingColor && (
                  <button
                    type="button"
                    aria-label={`Delete ${marker.label}`}
                    className="no-drag grid size-4 place-items-center rounded-full text-muted-foreground hover:bg-white/10 hover:text-foreground"
                    // Keep the input's blur from saving before the delete lands.
                    onMouseDown={(event) => event.preventDefault()}
                    onClick={() => {
                      setEditing(null);
                      onDelete(marker);
                    }}
                  >
                    <icons.x size={10} strokeWidth={2.2} />
                  </button>
                )}
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}
