import type { VirtualItem } from "@tanstack/svelte-virtual";
import type { Track } from "$lib/types";

export const TRACK_ROW_HEIGHT = 52; // компактная строка (M3 56dp уменьшена по фидбеку)

export type JumpDirection = "up" | "down" | null;

export interface ResolvedVirtualTrackRow {
  vRow: VirtualItem;
  track: Track;
}

/**
 * Safely pairs virtualizer rows with current track list items, skipping
 * stale out-of-range indices while the virtualizer catches up to a shrunk list.
 */
export function resolveVirtualTrackRows(
  virtualItems: VirtualItem[],
  tracks: Track[]
): ResolvedVirtualTrackRow[] {
  const rows: ResolvedVirtualTrackRow[] = [];
  for (const vRow of virtualItems) {
    const track = tracks[vRow.index];
    if (track) {
      rows.push({ vRow, track });
    }
  }
  return rows;
}

/**
 * Returns true if the current scroll offset lies past the end of the resized list.
 */
export function shouldResetScrollTop(
  scrollTop: number,
  itemCount: number,
  rowHeight = TRACK_ROW_HEIGHT
): boolean {
  if (scrollTop <= 0) return false;
  return scrollTop >= itemCount * rowHeight;
}

/**
 * Determines whether the currently playing track row is scrolled outside the
 * visible viewport and in which direction the user needs to scroll to return.
 */
export function computeJumpToCurrentDirection(
  currentIndex: number,
  scrollTop: number,
  viewportHeight: number,
  rowHeight = TRACK_ROW_HEIGHT,
  paddingTop = 0
): JumpDirection {
  if (currentIndex < 0 || viewportHeight <= 0 || rowHeight <= 0) {
    return null;
  }
  const rowTop = paddingTop + currentIndex * rowHeight;
  const rowBottom = rowTop + rowHeight;
  if (rowBottom <= scrollTop) {
    return "up";
  }
  if (rowTop >= scrollTop + viewportHeight) {
    return "down";
  }
  return null;
}

/**
 * Computes the scrollTop offset that centers the target row in the viewport.
 */
export function computeCenteredScrollTop(
  targetIndex: number,
  viewportHeight: number,
  rowHeight = TRACK_ROW_HEIGHT,
  paddingTop = 0
): number {
  if (targetIndex < 0 || viewportHeight <= 0 || rowHeight <= 0) {
    return 0;
  }
  const rowCenter = paddingTop + targetIndex * rowHeight + rowHeight / 2;
  return Math.max(0, Math.round(rowCenter - viewportHeight / 2));
}
