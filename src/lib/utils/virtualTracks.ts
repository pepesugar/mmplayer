import type { VirtualItem } from "@tanstack/svelte-virtual";
import type { Track } from "$lib/types";

export const TRACK_ROW_HEIGHT = 52;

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
