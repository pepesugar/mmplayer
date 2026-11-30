import { describe, expect, it } from "vitest";
import {
  computeAutoScrollDelta,
  computeInitialQueueScrollTop,
  computeInsertIndex,
  computeInsertIndexFromRects,
  computeInsertLineY,
  computeQueueWindow,
  formatQueueDurationRu,
  formatTrackCountRu,
  QUEUE_ROW_HEIGHT,
  resolveDropTargetIndex,
} from "./queueDnd";

describe("computeInsertIndex", () => {
  it("snaps to top or bottom boundary of rows based on midpoint", () => {
    const containerTop = 100;
    // Upper half of row 0 -> insert before row 0
    expect(computeInsertIndex(110, containerTop, 0, 5, 56)).toBe(0);
    // Lower half of row 0 -> insert between row 0 and row 1
    expect(computeInsertIndex(140, containerTop, 0, 5, 56)).toBe(1);
    // With scrollTop offset (1 full row scrolled)
    expect(computeInsertIndex(140, containerTop, 56, 5, 56)).toBe(2);
  });

  it("clamps out-of-bounds pointer coordinates to 0..=itemCount", () => {
    expect(computeInsertIndex(10, 100, 0, 5, 56)).toBe(0);
    expect(computeInsertIndex(900, 100, 0, 5, 56)).toBe(5);
    expect(computeInsertIndex(150, 100, 0, 0, 56)).toBe(0);
  });
});

describe("resolveDropTargetIndex", () => {
  it("returns null for no-op insertion gaps adjacent to fromIndex", () => {
    expect(resolveDropTargetIndex(2, 2, 5)).toBeNull();
    expect(resolveDropTargetIndex(2, 3, 5)).toBeNull();
  });

  it("adjusts target index when dragging downward", () => {
    // Drag index 0 to gap 3 (between 2 and 3) -> lands at index 2
    expect(resolveDropTargetIndex(0, 3, 5)).toBe(2);
    // Drag index 0 to end gap 5 -> lands at last index 4
    expect(resolveDropTargetIndex(0, 5, 5)).toBe(4);
  });

  it("keeps insertIndex when dragging upward", () => {
    // Drag index 3 to gap 0 (top) -> lands at index 0
    expect(resolveDropTargetIndex(3, 0, 5)).toBe(0);
    // Drag index 4 to gap 2 -> lands at index 2
    expect(resolveDropTargetIndex(4, 2, 5)).toBe(2);
  });

  it("handles degenerate list sizes safely", () => {
    expect(resolveDropTargetIndex(0, 1, 1)).toBeNull();
    expect(resolveDropTargetIndex(-1, 2, 5)).toBeNull();
  });
});

describe("computeAutoScrollDelta", () => {
  it("returns negative delta near top edge, positive near bottom, 0 in middle", () => {
    expect(computeAutoScrollDelta(105, 100, 500, 48, 14)).toBeLessThan(0);
    expect(computeAutoScrollDelta(495, 100, 500, 48, 14)).toBeGreaterThan(0);
    expect(computeAutoScrollDelta(300, 100, 500, 48, 14)).toBe(0);
  });
});

describe("computeInitialQueueScrollTop", () => {
  it("keeps up to 3 previous tracks visible above the current track", () => {
    expect(computeInitialQueueScrollTop(0, 10)).toBe(0);
    expect(computeInitialQueueScrollTop(2, 10)).toBe(0);
    expect(computeInitialQueueScrollTop(3, 10)).toBe(0);
    expect(computeInitialQueueScrollTop(6, 10)).toBe(3 * QUEUE_ROW_HEIGHT);
  });
});

describe("Russian queue summary formatters", () => {
  it("pluralizes track counts accurately", () => {
    expect(formatTrackCountRu(1)).toBe("1 трек");
    expect(formatTrackCountRu(2)).toBe("2 трека");
    expect(formatTrackCountRu(5)).toBe("5 треков");
    expect(formatTrackCountRu(11)).toBe("11 треков");
    expect(formatTrackCountRu(21)).toBe("21 трек");
    expect(formatTrackCountRu(24)).toBe("24 трека");
  });

  it("formats durations in minutes and hours", () => {
    expect(formatQueueDurationRu(33 * 60_000)).toBe("33 мин.");
    expect(formatQueueDurationRu(60 * 60_000)).toBe("1 ч");
    expect(formatQueueDurationRu(72 * 60_000)).toBe("1 ч 12 мин.");
  });
});

describe("computeQueueWindow", () => {
  it("slices large queues to at most 3 history + current + 20 upcoming", () => {
    const win = computeQueueWindow(3500, 100);
    expect(win).toEqual({
      start: 97,
      end: 121,
      hiddenBefore: 97,
      hiddenAfter: 3379,
    });
    expect(win.end - win.start).toBe(24);
  });

  it("handles start of queue, end of queue, and stopped state", () => {
    expect(computeQueueWindow(50, 0)).toEqual({
      start: 0,
      end: 21,
      hiddenBefore: 0,
      hiddenAfter: 29,
    });
    expect(computeQueueWindow(10, 8)).toEqual({
      start: 5,
      end: 10,
      hiddenBefore: 5,
      hiddenAfter: 0,
    });
    expect(computeQueueWindow(100, -1)).toEqual({
      start: 0,
      end: 20,
      hiddenBefore: 0,
      hiddenAfter: 80,
    });
    expect(computeQueueWindow(0, -1)).toEqual({
      start: 0,
      end: 0,
      hiddenBefore: 0,
      hiddenAfter: 0,
    });
  });
});

describe("rect-based DnD helpers", () => {
  const rects = [
    { top: 100, bottom: 156 },
    { top: 156, bottom: 212 },
    // gap for section header between row 1 and row 2
    { top: 244, bottom: 300 },
  ];

  it("resolves insertion index across section header gaps", () => {
    expect(computeInsertIndexFromRects(110, rects)).toBe(0);
    expect(computeInsertIndexFromRects(140, rects)).toBe(1);
    expect(computeInsertIndexFromRects(220, rects)).toBe(2);
    expect(computeInsertIndexFromRects(290, rects)).toBe(3);
  });

  it("places insertion line cleanly at edges and between rows", () => {
    expect(computeInsertLineY(0, rects, 100, 0)).toBe(0);
    expect(computeInsertLineY(1, rects, 100, 0)).toBe(56);
    expect(computeInsertLineY(2, rects, 100, 0)).toBe(128);
    expect(computeInsertLineY(3, rects, 100, 0)).toBe(200);
  });
});
