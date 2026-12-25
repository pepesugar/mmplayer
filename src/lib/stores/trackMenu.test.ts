import { describe, expect, it } from "vitest";
import { INITIAL_TRACKS } from "$lib/api/mockData";
import {
  computeTrackMenuPosition,
  shouldAllowNativeContextMenu,
  TrackMenuStore,
} from "./trackMenu.svelte";

describe("computeTrackMenuPosition", () => {
  it("positions menu at cursor when space is available and flips near right/bottom edges", () => {
    const normal = computeTrackMenuPosition(200, 150, 1280, 720, "cursor");
    expect(normal).toEqual({ left: 200, top: 150 });

    const nearBottomRight = computeTrackMenuPosition(
      1250,
      700,
      1280,
      720,
      "cursor"
    );
    expect(nearBottomRight.left).toBeLessThanOrEqual(1280 - 224 - 12);
    expect(nearBottomRight.top).toBeLessThan(700);
    expect(nearBottomRight.top).toBeGreaterThanOrEqual(12);
  });

  it("aligns menu to button left offset and accounts for extra playlist-remove item", () => {
    const pos = computeTrackMenuPosition(900, 620, 1280, 720, "button", true);
    expect(pos.left).toBe(900 - 224 + 32);
    expect(pos.top).toBeLessThan(620);
  });
});

describe("shouldAllowNativeContextMenu", () => {
  it("allows native context menu only on editable inputs and textareas", () => {
    expect(shouldAllowNativeContextMenu({ tagName: "INPUT", type: "text" })).toBe(true);
    expect(shouldAllowNativeContextMenu({ tagName: "INPUT", type: "search" })).toBe(true);
    expect(shouldAllowNativeContextMenu({ tagName: "TEXTAREA" })).toBe(true);
    expect(shouldAllowNativeContextMenu({ tagName: "DIV", isContentEditable: true })).toBe(true);

    expect(shouldAllowNativeContextMenu({ tagName: "INPUT", type: "range" })).toBe(false);
    expect(shouldAllowNativeContextMenu({ tagName: "DIV" })).toBe(false);
    expect(shouldAllowNativeContextMenu({ tagName: "BUTTON" })).toBe(false);
    expect(shouldAllowNativeContextMenu(null)).toBe(false);
  });
});

describe("TrackMenuStore", () => {
  it("opens at cursor with preventDefault/stopPropagation and closes cleanly", () => {
    const store = new TrackMenuStore();
    const track = INITIAL_TRACKS[0];
    let prevented = false;
    let stopped = false;

    const fakeEvent = {
      clientX: 320,
      clientY: 240,
      preventDefault: () => {
        prevented = true;
      },
      stopPropagation: () => {
        stopped = true;
      },
    } as unknown as MouseEvent;

    store.openAtCursor({ track, tracks: INITIAL_TRACKS, index: 0 }, fakeEvent);
    expect(prevented).toBe(true);
    expect(stopped).toBe(true);
    expect(store.isOpen).toBe(true);
    expect(store.align).toBe("cursor");
    expect(store.anchorX).toBe(320);
    expect(store.anchorY).toBe(240);
    expect(store.request?.track.id).toBe(track.id);

    store.close();
    expect(store.isOpen).toBe(false);
    expect(store.request).toBeNull();

    store.reopen({
      request: { track, tracks: INITIAL_TRACKS, index: 0 },
      anchorX: 320,
      anchorY: 240,
      align: "cursor",
    });
    expect(store.isOpen).toBe(true);
    expect(store.anchorX).toBe(320);
    expect(store.anchorY).toBe(240);
    expect(store.align).toBe("cursor");
    expect(store.request?.track.id).toBe(track.id);
  });
});
