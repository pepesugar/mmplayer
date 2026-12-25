import type { RepeatMode } from "$lib/types";

export const MAX_COVER_SLIDE_DISTANCE = 5;
export const STEP_HINT_TTL_MS = 600;

export type TrackSlideDirection = 1 | -1;
export type TrackTransitionMode = "none" | "slide" | "fade";

export interface TrackTransitionSpec {
  mode: TrackTransitionMode;
  direction: TrackSlideDirection;
}

export interface TrackStepHint {
  direction: TrackSlideDirection;
  at: number;
}

export interface TrackTransitionContext {
  prevTrackId: number | null;
  nextTrackId: number | null;
  prevQueueIndex: number;
  nextQueueIndex: number;
  prevQueueIds: readonly number[];
  nextQueueIds: readonly number[];
  repeatMode: RepeatMode;
  stepHint?: TrackStepHint | null;
  now?: number;
  reducedMotion?: boolean;
  maxSlideDistance?: number;
}

function isSameQueue(
  a: readonly number[],
  b: readonly number[]
): boolean {
  if (a === b) return a.length > 0;
  if (a.length === 0 || a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

function resolveIndexInQueue(
  queueIds: readonly number[],
  hintedIndex: number,
  trackId: number
): number {
  if (
    hintedIndex >= 0 &&
    hintedIndex < queueIds.length &&
    queueIds[hintedIndex] === trackId
  ) {
    return hintedIndex;
  }
  return queueIds.indexOf(trackId);
}

/**
 * Determines how the fullscreen cover art should transition when switching tracks:
 * - `"none"` on initial mount or when the track did not change;
 * - `"slide"` (left/right) for nearby steps in the same queue (`distance <= 5`),
 *   including `repeatMode === "all"` wrap-around from last -> first or first -> last;
 * - `"fade"` for long jumps (`distance > 5`), queue replacements, or reduced motion.
 */
export function resolveTrackTransition(
  ctx: TrackTransitionContext
): TrackTransitionSpec {
  const {
    prevTrackId,
    nextTrackId,
    prevQueueIndex,
    nextQueueIndex,
    prevQueueIds,
    nextQueueIds,
    repeatMode,
    stepHint = null,
    now = Date.now(),
    reducedMotion = false,
    maxSlideDistance = MAX_COVER_SLIDE_DISTANCE,
  } = ctx;

  if (
    prevTrackId === null ||
    nextTrackId === null ||
    prevTrackId === nextTrackId
  ) {
    return { mode: "none", direction: 1 };
  }

  if (reducedMotion) {
    return { mode: "fade", direction: 1 };
  }

  const freshHint =
    stepHint && now - stepHint.at <= STEP_HINT_TTL_MS ? stepHint : null;

  if (isSameQueue(prevQueueIds, nextQueueIds)) {
    const len = nextQueueIds.length;
    const prevIdx = resolveIndexInQueue(prevQueueIds, prevQueueIndex, prevTrackId);
    const nextIdx = resolveIndexInQueue(nextQueueIds, nextQueueIndex, nextTrackId);

    if (prevIdx >= 0 && nextIdx >= 0 && prevIdx !== nextIdx) {
      const delta = nextIdx - prevIdx;
      const absDelta = Math.abs(delta);

      if (repeatMode === "all" && len > 1) {
        const forwardWrap = (nextIdx - prevIdx + len) % len;
        const backwardWrap = (prevIdx - nextIdx + len) % len;

        if (freshHint) {
          const directedDist =
            freshHint.direction === 1 ? forwardWrap : backwardWrap;
          if (directedDist >= 1 && directedDist <= maxSlideDistance) {
            return { mode: "slide", direction: freshHint.direction };
          }
          return { mode: "fade", direction: freshHint.direction };
        }

        if (absDelta <= maxSlideDistance) {
          return { mode: "slide", direction: delta > 0 ? 1 : -1 };
        }
        if (forwardWrap >= 1 && forwardWrap <= maxSlideDistance) {
          return { mode: "slide", direction: 1 };
        }
        if (backwardWrap >= 1 && backwardWrap <= maxSlideDistance) {
          return { mode: "slide", direction: -1 };
        }
        return { mode: "fade", direction: delta > 0 ? 1 : -1 };
      }

      if (absDelta <= maxSlideDistance) {
        return { mode: "slide", direction: delta > 0 ? 1 : -1 };
      }
      return { mode: "fade", direction: delta > 0 ? 1 : -1 };
    }
  }

  if (freshHint) {
    return { mode: "slide", direction: freshHint.direction };
  }

  return { mode: "fade", direction: 1 };
}

/**
 * Returns the immediate previous and next track IDs around `queueIndex` for
 * cover preloading (respecting `repeatMode === "all"` wrap-around).
 */
export function getAdjacentTrackIds(
  queueIds: readonly number[],
  queueIndex: number,
  repeatMode: RepeatMode
): { prevId: number | null; nextId: number | null } {
  const len = queueIds.length;
  if (len < 2 || queueIndex < 0 || queueIndex >= len) {
    return { prevId: null, nextId: null };
  }

  let prevId: number | null = null;
  if (queueIndex > 0) {
    prevId = queueIds[queueIndex - 1];
  } else if (repeatMode === "all") {
    prevId = queueIds[len - 1];
  }

  let nextId: number | null = null;
  if (queueIndex + 1 < len) {
    nextId = queueIds[queueIndex + 1];
  } else if (repeatMode === "all") {
    nextId = queueIds[0];
  }

  const currentId = queueIds[queueIndex];
  return {
    prevId: prevId !== currentId ? prevId : null,
    nextId: nextId !== currentId ? nextId : null,
  };
}
