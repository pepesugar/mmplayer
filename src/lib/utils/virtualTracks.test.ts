import { createVirtualizer, type VirtualItem } from "@tanstack/svelte-virtual";
import { get } from "svelte/store";
import { describe, expect, it } from "vitest";
import tracksViewSource from "$lib/components/views/TracksView.svelte?raw";
import { INITIAL_TRACKS } from "$lib/api/mockData";
import {
  computeCenteredScrollTop,
  computeJumpToCurrentDirection,
  resolveVirtualTrackRows,
  shouldResetScrollTop,
  TRACK_ROW_HEIGHT,
} from "./virtualTracks";

function makeVirtualItem(index: number): VirtualItem {
  return {
    key: index,
    index,
    start: index * TRACK_ROW_HEIGHT,
    end: (index + 1) * TRACK_ROW_HEIGHT,
    size: TRACK_ROW_HEIGHT,
    lane: 0,
  };
}

function createMockScrollElement(height: number): HTMLDivElement {
  const listeners = new Map<string, Set<EventListener>>();
  const mockWindow = {
    ResizeObserver: undefined,
    addEventListener: () => {},
    removeEventListener: () => {},
    setTimeout: globalThis.setTimeout.bind(globalThis),
    clearTimeout: globalThis.clearTimeout.bind(globalThis),
  };
  return {
    scrollTop: 0,
    scrollLeft: 0,
    scrollHeight: 5000,
    clientHeight: height,
    ownerDocument: { defaultView: mockWindow },
    getBoundingClientRect: () => ({
      width: 900,
      height,
      top: 0,
      left: 0,
      bottom: height,
      right: 900,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    }),
    addEventListener: (type: string, cb: EventListener) => {
      if (!listeners.has(type)) listeners.set(type, new Set());
      listeners.get(type)!.add(cb);
    },
    removeEventListener: (type: string, cb: EventListener) => {
      listeners.get(type)?.delete(cb);
    },
    scrollTo: () => {},
  } as unknown as HTMLDivElement;
}

describe("virtualTracks", () => {
  it("skips out-of-range virtual rows when track list shrinks", () => {
    const subset = INITIAL_TRACKS.slice(0, 2);
    const staleVirtualItems = [0, 1, 2, 3, 10].map(makeVirtualItem);

    const resolved = resolveVirtualTrackRows(staleVirtualItems, subset);
    expect(resolved).toHaveLength(2);
    expect(resolved.map((r) => r.track.id)).toEqual(subset.map((t) => t.id));
  });

  it("detects when scrollTop exceeds resized list height", () => {
    expect(shouldResetScrollTop(0, 0)).toBe(false);
    expect(shouldResetScrollTop(0, 10)).toBe(false);
    expect(shouldResetScrollTop(100, 10, 52)).toBe(false);
    expect(shouldResetScrollTop(520, 10, 52)).toBe(true);
    expect(shouldResetScrollTop(2000, 3, 52)).toBe(true);
  });

  it("populates virtual items once scrollElement mounts via setOptions", () => {
    let scrollEl: HTMLDivElement | null = null;
    const virtualizer = createVirtualizer<HTMLDivElement, HTMLDivElement>({
      count: 0,
      getScrollElement: () => scrollEl,
      estimateSize: () => TRACK_ROW_HEIGHT,
      overscan: 4,
    });

    // Keep subscription active like Svelte's `$virtualizer`
    const unsub = virtualizer.subscribe(() => {});
    try {
      expect(get(virtualizer).getVirtualItems()).toHaveLength(0);

      // Simulate bind:this={scrollEl} after mount + tracks loaded
      scrollEl = createMockScrollElement(400);
      get(virtualizer).setOptions({
        count: INITIAL_TRACKS.length,
        getScrollElement: () => scrollEl,
      });

      const items = get(virtualizer).getVirtualItems();
      expect(items.length).toBeGreaterThan(0);
      expect(resolveVirtualTrackRows(items, INITIAL_TRACKS).length).toBe(
        items.length
      );
    } finally {
      unsub();
    }
  });

  it("computes jump-to-current direction (up, down, or hidden when visible)", () => {
    // Viewport: [500, 900] (height 400), row height 52
    // Row 0 -> [0, 52] <= 500 -> above viewport -> "up"
    expect(computeJumpToCurrentDirection(0, 500, 400, 52)).toBe("up");
    // Row 10 -> [520, 572] -> inside [500, 900] -> null (visible)
    expect(computeJumpToCurrentDirection(10, 500, 400, 52)).toBeNull();
    // Row 20 -> [1040, 1092] >= 900 -> below viewport -> "down"
    expect(computeJumpToCurrentDirection(20, 500, 400, 52)).toBe("down");
    // Missing track or invalid viewport -> null
    expect(computeJumpToCurrentDirection(-1, 500, 400, 52)).toBeNull();
    expect(computeJumpToCurrentDirection(5, 0, 0, 52)).toBeNull();
  });

  it("computes centered scroll offset clamped to 0", () => {
    expect(computeCenteredScrollTop(0, 400, 52, 6)).toBe(0);
    // Row 20 center = 6 + 20 * 52 + 26 = 1072; minus 200 = 872
    expect(computeCenteredScrollTop(20, 400, 52, 6)).toBe(872);
  });

  it("renders floating jump-to-current button without border outline", () => {
    const match = tracksViewSource.match(
      /<button[\s\S]*?aria-label="Перейти к текущему треку"[\s\S]*?<\/button>/
    );
    expect(match).not.toBeNull();
    const buttonMarkup = match![0];
    expect(buttonMarkup).not.toMatch(/\bborder\b/);
    expect(buttonMarkup).not.toContain("border-color");
  });
});
