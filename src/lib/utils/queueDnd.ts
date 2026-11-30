export const QUEUE_ROW_HEIGHT = 56;
export const QUEUE_HISTORY_PREVIEW = 3;
export const QUEUE_MAX_HISTORY = 3;
export const QUEUE_MAX_UPCOMING = 20;
export const DRAG_THRESHOLD_PX = 5;

export interface QueueWindow {
  /** Inclusive start index in the full queue. */
  start: number;
  /** Exclusive end index in the full queue. */
  end: number;
  /** Number of older history tracks hidden before `start`. */
  hiddenBefore: number;
  /** Number of upcoming tracks hidden after `end`. */
  hiddenAfter: number;
}

export interface RowVerticalBounds {
  top: number;
  bottom: number;
}

/**
 * Computes the visible sliding window of the queue:
 * up to `maxHistory` previous tracks + current track + up to `maxUpcoming` next tracks.
 */
export function computeQueueWindow(
  totalCount: number,
  currentIndex: number,
  maxHistory = QUEUE_MAX_HISTORY,
  maxUpcoming = QUEUE_MAX_UPCOMING
): QueueWindow {
  if (totalCount <= 0) {
    return { start: 0, end: 0, hiddenBefore: 0, hiddenAfter: 0 };
  }
  const safeHistory = Math.max(0, maxHistory);
  const safeUpcoming = Math.max(1, maxUpcoming);

  if (currentIndex < 0 || currentIndex >= totalCount) {
    const end = Math.min(totalCount, safeUpcoming);
    return {
      start: 0,
      end,
      hiddenBefore: 0,
      hiddenAfter: totalCount - end,
    };
  }

  const start = Math.max(0, currentIndex - safeHistory);
  const end = Math.min(totalCount, currentIndex + 1 + safeUpcoming);
  return {
    start,
    end,
    hiddenBefore: start,
    hiddenAfter: totalCount - end,
  };
}

/**
 * Computes the local insertion gap `0..=rowRects.length` by comparing
 * `pointerClientY` against each rendered row's vertical midpoint.
 * Works accurately even when section dividers appear between rows.
 */
export function computeInsertIndexFromRects(
  pointerClientY: number,
  rowRects: RowVerticalBounds[]
): number {
  for (let i = 0; i < rowRects.length; i += 1) {
    const mid = (rowRects[i].top + rowRects[i].bottom) / 2;
    if (pointerClientY < mid) {
      return i;
    }
  }
  return rowRects.length;
}

/**
 * Computes the Y offset (in scroll-container content coordinates) for the
 * horizontal insertion indicator line corresponding to `insertLocalIndex`.
 */
export function computeInsertLineY(
  insertLocalIndex: number,
  rowRects: RowVerticalBounds[],
  containerTop: number,
  scrollTop: number
): number {
  if (rowRects.length === 0) return 0;
  if (insertLocalIndex <= 0) {
    return rowRects[0].top - containerTop + scrollTop;
  }
  if (insertLocalIndex >= rowRects.length) {
    return rowRects[rowRects.length - 1].bottom - containerTop + scrollTop;
  }
  const prevBottom = rowRects[insertLocalIndex - 1].bottom;
  const nextTop = rowRects[insertLocalIndex].top;
  return (prevBottom + nextTop) / 2 - containerTop + scrollTop;
}

/**
 * Computes the insertion gap index `0..=itemCount` for a vertical pointer
 * coordinate inside a scrollable virtualized queue list.
 */
export function computeInsertIndex(
  pointerClientY: number,
  containerTop: number,
  scrollTop: number,
  itemCount: number,
  rowHeight = QUEUE_ROW_HEIGHT
): number {
  if (itemCount <= 0 || rowHeight <= 0) return 0;
  const listY = pointerClientY - containerTop + scrollTop;
  const raw = Math.round(listY / rowHeight);
  return Math.max(0, Math.min(itemCount, raw));
}

/**
 * Converts a drag source index and insertion gap index (`0..=itemCount`) into
 * the final `toIndex` expected by `Queue::move_item(from, to)`.
 * Returns `null` when dropping at the insertion gap would not change order.
 */
export function resolveDropTargetIndex(
  fromIndex: number,
  insertIndex: number,
  itemCount: number
): number | null {
  if (itemCount <= 1 || fromIndex < 0 || fromIndex >= itemCount) {
    return null;
  }
  const clampedInsert = Math.max(0, Math.min(itemCount, insertIndex));
  if (clampedInsert === fromIndex || clampedInsert === fromIndex + 1) {
    return null;
  }
  const target = clampedInsert > fromIndex ? clampedInsert - 1 : clampedInsert;
  const clampedTarget = Math.max(0, Math.min(itemCount - 1, target));
  return clampedTarget === fromIndex ? null : clampedTarget;
}

/**
 * Returns a per-frame vertical scroll delta (px) when the pointer nears the
 * top or bottom edge of the scrollable queue container during a drag.
 */
export function computeAutoScrollDelta(
  pointerClientY: number,
  containerTop: number,
  containerBottom: number,
  edgeZonePx = 48,
  maxSpeedPx = 14
): number {
  if (edgeZonePx <= 0 || maxSpeedPx <= 0 || containerBottom <= containerTop) {
    return 0;
  }
  const distTop = pointerClientY - containerTop;
  if (distTop < edgeZonePx) {
    const ratio = Math.min(1, Math.max(0, (edgeZonePx - distTop) / edgeZonePx));
    return -Math.round(ratio * maxSpeedPx);
  }
  const distBottom = containerBottom - pointerClientY;
  if (distBottom < edgeZonePx) {
    const ratio = Math.min(
      1,
      Math.max(0, (edgeZonePx - distBottom) / edgeZonePx)
    );
    return Math.round(ratio * maxSpeedPx);
  }
  return 0;
}

/**
 * Computes the initial scrollTop so that up to `historyPreview` previously
 * played tracks appear above the currently playing track when the popup opens.
 */
export function computeInitialQueueScrollTop(
  currentIndex: number,
  itemCount: number,
  rowHeight = QUEUE_ROW_HEIGHT,
  historyPreview = QUEUE_HISTORY_PREVIEW
): number {
  if (itemCount <= 0 || currentIndex <= 0 || rowHeight <= 0) {
    return 0;
  }
  const clampedCurrent = Math.min(currentIndex, itemCount - 1);
  const firstVisible = Math.max(0, clampedCurrent - Math.max(0, historyPreview));
  return firstVisible * rowHeight;
}

/**
 * Russian pluralization for track count (1 трек / 2 трека / 5 треков).
 */
export function formatTrackCountRu(count: number): string {
  const abs = Math.abs(Math.trunc(count));
  const mod100 = abs % 100;
  const mod10 = abs % 10;
  if (mod100 >= 11 && mod100 <= 14) return `${abs} треков`;
  if (mod10 === 1) return `${abs} трек`;
  if (mod10 >= 2 && mod10 <= 4) return `${abs} трека`;
  return `${abs} треков`;
}

/**
 * Formats total queue duration concisely ("33 мин.", "1 ч 12 мин.").
 */
export function formatQueueDurationRu(totalDurationMs: number): string {
  const totalMinutes = Math.max(0, Math.round(totalDurationMs / 60_000));
  if (totalMinutes < 60) {
    return `${totalMinutes} мин.`;
  }
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;
  return minutes > 0 ? `${hours} ч ${minutes} мин.` : `${hours} ч`;
}
