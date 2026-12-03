import { useCallback, useEffect, useMemo, useRef, useState } from "react";

export type VirtualRow = {
  index: number;
  start: number;
};

function computeWindow(
  scrollTop: number,
  viewportHeight: number,
  itemCount: number,
  itemHeight: number,
  overscan: number,
): { start: number; end: number } {
  if (itemCount === 0 || viewportHeight === 0) return { start: 0, end: -1 };
  const start = Math.min(
    itemCount - 1,
    Math.max(0, Math.floor(scrollTop / itemHeight) - overscan),
  );
  const end = Math.min(
    itemCount - 1,
    Math.ceil((scrollTop + viewportHeight) / itemHeight) + overscan,
  );
  return { start, end };
}

export function useVirtualList({
  itemCount,
  itemHeight,
  overscan = 8,
}: {
  itemCount: number;
  itemHeight: number;
  overscan?: number;
}) {
  const [container, setContainer] = useState<HTMLDivElement | null>(null);
  const [viewportHeight, setViewportHeight] = useState(0);
  const scrollTopRef = useRef(0);
  const [windowRange, setWindowRange] = useState<{ start: number; end: number }>({
    start: 0,
    end: -1,
  });

  const syncWindow = useCallback(
    (nextScrollTop: number, nextViewportHeight: number, nextItemCount: number) => {
      const next = computeWindow(
        nextScrollTop,
        nextViewportHeight,
        nextItemCount,
        itemHeight,
        overscan,
      );
      setWindowRange((prev) =>
        prev.start === next.start && prev.end === next.end ? prev : next,
      );
    },
    [itemHeight, overscan],
  );

  useEffect(() => {
    if (!container) return;

    const updateSize = () => {
      const height = container.clientHeight;
      setViewportHeight(height);
      syncWindow(container.scrollTop, height, itemCount);
    };
    updateSize();

    const resizeObserver = new ResizeObserver(updateSize);
    resizeObserver.observe(container);
    return () => resizeObserver.disconnect();
  }, [container, itemCount, syncWindow]);

  useEffect(() => {
    syncWindow(scrollTopRef.current, viewportHeight, itemCount);
  }, [itemCount, syncWindow, viewportHeight]);

  const onScroll = useCallback(
    (event: React.UIEvent<HTMLDivElement>) => {
      const nextScrollTop = event.currentTarget.scrollTop;
      scrollTopRef.current = nextScrollTop;
      // Only re-render when the visible row window actually moves by at least one row.
      syncWindow(nextScrollTop, viewportHeight, itemCount);
    },
    [itemCount, syncWindow, viewportHeight],
  );

  const scrollToOffset = useCallback(
    (offset: number) => {
      const nextScrollTop = Math.max(0, offset);
      scrollTopRef.current = nextScrollTop;
      if (container) container.scrollTop = nextScrollTop;
      syncWindow(nextScrollTop, container?.clientHeight ?? viewportHeight, itemCount);
    },
    [container, itemCount, syncWindow, viewportHeight],
  );

  const rows = useMemo<VirtualRow[]>(() => {
    if (windowRange.end < windowRange.start) return [];
    const count = windowRange.end - windowRange.start + 1;
    return Array.from({ length: count }, (_, offset) => {
      const index = windowRange.start + offset;
      return { index, start: index * itemHeight };
    });
  }, [itemHeight, windowRange.end, windowRange.start]);

  const scrollToIndex = useCallback(
    (index: number, align: "center" | "nearest" = "center") => {
      if (!container || index < 0 || index >= itemCount) return;

      const itemTop = index * itemHeight;
      const itemBottom = itemTop + itemHeight;
      const viewTop = container.scrollTop;
      const viewBottom = viewTop + container.clientHeight;

      if (align === "nearest" && itemTop >= viewTop && itemBottom <= viewBottom) return;

      const offset =
        align === "center"
          ? itemTop - (container.clientHeight - itemHeight) / 2
          : itemTop < viewTop
            ? itemTop
            : itemBottom - container.clientHeight;
      const nextScrollTop = Math.max(
        0,
        Math.min(offset, itemCount * itemHeight - container.clientHeight),
      );
      scrollTopRef.current = nextScrollTop;
      container.scrollTop = nextScrollTop;
      syncWindow(nextScrollTop, container.clientHeight, itemCount);
    },
    [container, itemCount, itemHeight, syncWindow],
  );

  return {
    container,
    containerRef: setContainer,
    onScroll,
    rows,
    scrollTop: scrollTopRef.current,
    totalHeight: itemCount * itemHeight,
    scrollToIndex,
    scrollToOffset,
  };
}
