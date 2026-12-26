import { describe, expect, it } from "vitest";
import fullscreenPlayerSource from "$lib/components/player/FullscreenPlayer.svelte?raw";
import {
  MAX_COVER_SLIDE_DISTANCE,
  getAdjacentTrackIds,
  resolveTrackTransition,
} from "./trackTransition";

const QUEUE_10 = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];

describe("resolveTrackTransition", () => {
  it("returns mode 'none' on initial mount or when track ID is unchanged", () => {
    expect(
      resolveTrackTransition({
        prevTrackId: null,
        nextTrackId: 1,
        prevQueueIndex: -1,
        nextQueueIndex: 0,
        prevQueueIds: [],
        nextQueueIds: QUEUE_10,
        repeatMode: "off",
      })
    ).toEqual({ mode: "none", direction: 1 });

    expect(
      resolveTrackTransition({
        prevTrackId: 3,
        nextTrackId: 3,
        prevQueueIndex: 2,
        nextQueueIndex: 2,
        prevQueueIds: QUEUE_10,
        nextQueueIds: QUEUE_10,
        repeatMode: "off",
      })
    ).toEqual({ mode: "none", direction: 1 });
  });

  it("slides forward and backward for steps within MAX_COVER_SLIDE_DISTANCE (5)", () => {
    expect(MAX_COVER_SLIDE_DISTANCE).toBe(5);

    // +1 step forward
    expect(
      resolveTrackTransition({
        prevTrackId: 2,
        nextTrackId: 3,
        prevQueueIndex: 1,
        nextQueueIndex: 2,
        prevQueueIds: QUEUE_10,
        nextQueueIds: QUEUE_10,
        repeatMode: "off",
      })
    ).toEqual({ mode: "slide", direction: 1 });

    // +5 steps forward (exact boundary)
    expect(
      resolveTrackTransition({
        prevTrackId: 1,
        nextTrackId: 6,
        prevQueueIndex: 0,
        nextQueueIndex: 5,
        prevQueueIds: QUEUE_10,
        nextQueueIds: QUEUE_10,
        repeatMode: "off",
      })
    ).toEqual({ mode: "slide", direction: 1 });

    // -1 step backward
    expect(
      resolveTrackTransition({
        prevTrackId: 5,
        nextTrackId: 4,
        prevQueueIndex: 4,
        nextQueueIndex: 3,
        prevQueueIds: QUEUE_10,
        nextQueueIds: QUEUE_10,
        repeatMode: "off",
      })
    ).toEqual({ mode: "slide", direction: -1 });

    // -5 steps backward (exact boundary)
    expect(
      resolveTrackTransition({
        prevTrackId: 8,
        nextTrackId: 3,
        prevQueueIndex: 7,
        nextQueueIndex: 2,
        prevQueueIds: QUEUE_10,
        nextQueueIds: QUEUE_10,
        repeatMode: "off",
      })
    ).toEqual({ mode: "slide", direction: -1 });
  });

  it("falls back to crossfade when jumping further than 5 tracks in the queue", () => {
    expect(
      resolveTrackTransition({
        prevTrackId: 1,
        nextTrackId: 7,
        prevQueueIndex: 0,
        nextQueueIndex: 6,
        prevQueueIds: QUEUE_10,
        nextQueueIds: QUEUE_10,
        repeatMode: "off",
      })
    ).toEqual({ mode: "fade", direction: 1 });

    expect(
      resolveTrackTransition({
        prevTrackId: 10,
        nextTrackId: 2,
        prevQueueIndex: 9,
        nextQueueIndex: 1,
        prevQueueIds: QUEUE_10,
        nextQueueIds: QUEUE_10,
        repeatMode: "off",
      })
    ).toEqual({ mode: "fade", direction: -1 });
  });

  it("slides smoothly on wrap-around when repeatMode is 'all'", () => {
    // Last -> First wraps forward (+1)
    expect(
      resolveTrackTransition({
        prevTrackId: 10,
        nextTrackId: 1,
        prevQueueIndex: 9,
        nextQueueIndex: 0,
        prevQueueIds: QUEUE_10,
        nextQueueIds: QUEUE_10,
        repeatMode: "all",
      })
    ).toEqual({ mode: "slide", direction: 1 });

    // First -> Last wraps backward (-1)
    expect(
      resolveTrackTransition({
        prevTrackId: 1,
        nextTrackId: 10,
        prevQueueIndex: 0,
        nextQueueIndex: 9,
        prevQueueIds: QUEUE_10,
        nextQueueIds: QUEUE_10,
        repeatMode: "all",
      })
    ).toEqual({ mode: "slide", direction: -1 });

    // 2-track queue with repeat=all respects explicit backward step hint
    expect(
      resolveTrackTransition({
        prevTrackId: 1,
        nextTrackId: 2,
        prevQueueIndex: 0,
        nextQueueIndex: 1,
        prevQueueIds: [1, 2],
        nextQueueIds: [1, 2],
        repeatMode: "all",
        stepHint: { direction: -1, at: 1000 },
        now: 1100,
      })
    ).toEqual({ mode: "slide", direction: -1 });
  });

  it("handles out-of-order Tauri IPC where trackId updates before queueIndex", () => {
    expect(
      resolveTrackTransition({
        prevTrackId: 3,
        nextTrackId: 4,
        prevQueueIndex: 2,
        nextQueueIndex: 2, // stale queueIndex before queue-changed arrives
        prevQueueIds: QUEUE_10,
        nextQueueIds: QUEUE_10,
        repeatMode: "off",
      })
    ).toEqual({ mode: "slide", direction: 1 });
  });

  it("uses crossfade when switching to a different queue without a step hint", () => {
    expect(
      resolveTrackTransition({
        prevTrackId: 1,
        nextTrackId: 99,
        prevQueueIndex: 0,
        nextQueueIndex: 0,
        prevQueueIds: QUEUE_10,
        nextQueueIds: [99, 100, 101],
        repeatMode: "off",
      })
    ).toEqual({ mode: "fade", direction: 1 });
  });

  it("uses fresh stepHint if queue changed mid-navigation, and ignores expired hints", () => {
    expect(
      resolveTrackTransition({
        prevTrackId: 1,
        nextTrackId: 99,
        prevQueueIndex: 0,
        nextQueueIndex: 0,
        prevQueueIds: QUEUE_10,
        nextQueueIds: [99, 100],
        repeatMode: "off",
        stepHint: { direction: -1, at: 1000 },
        now: 1200,
      })
    ).toEqual({ mode: "slide", direction: -1 });

    expect(
      resolveTrackTransition({
        prevTrackId: 1,
        nextTrackId: 99,
        prevQueueIndex: 0,
        nextQueueIndex: 0,
        prevQueueIds: QUEUE_10,
        nextQueueIds: [99, 100],
        repeatMode: "off",
        stepHint: { direction: -1, at: 1000 },
        now: 2500,
      })
    ).toEqual({ mode: "fade", direction: 1 });
  });

  it("downgrades to fade when reducedMotion is enabled", () => {
    expect(
      resolveTrackTransition({
        prevTrackId: 1,
        nextTrackId: 2,
        prevQueueIndex: 0,
        nextQueueIndex: 1,
        prevQueueIds: QUEUE_10,
        nextQueueIds: QUEUE_10,
        repeatMode: "off",
        reducedMotion: true,
      })
    ).toEqual({ mode: "fade", direction: 1 });
  });
});

describe("getAdjacentTrackIds", () => {
  it("returns prev and next track IDs for middle, start, and end positions", () => {
    expect(getAdjacentTrackIds([10, 20, 30], 1, "off")).toEqual({
      prevId: 10,
      nextId: 30,
    });
    expect(getAdjacentTrackIds([10, 20, 30], 0, "off")).toEqual({
      prevId: null,
      nextId: 20,
    });
    expect(getAdjacentTrackIds([10, 20, 30], 2, "off")).toEqual({
      prevId: 20,
      nextId: null,
    });
  });

  it("wraps around endpoints when repeatMode is 'all'", () => {
    expect(getAdjacentTrackIds([10, 20, 30], 0, "all")).toEqual({
      prevId: 30,
      nextId: 20,
    });
    expect(getAdjacentTrackIds([10, 20, 30], 2, "all")).toEqual({
      prevId: 20,
      nextId: 10,
    });
  });

  it("returns nulls for empty or single-track queues", () => {
    expect(getAdjacentTrackIds([], -1, "all")).toEqual({
      prevId: null,
      nextId: null,
    });
    expect(getAdjacentTrackIds([10], 0, "all")).toEqual({
      prevId: null,
      nextId: null,
    });
  });
});

describe("FullscreenPlayer cover frame layout & slide containment", () => {
  it("anchors and clips absolute cover slide layers inside every .cover-frame container", () => {
    const coverFrames = [
      ...fullscreenPlayerSource.matchAll(
        /<div\b[^>]*\bclass="[^"]*\bcover-frame\b[^"]*"[^>]*>/g
      ),
    ];
    // Both borderless and windowed fullscreen layouts must have a .cover-frame.
    expect(coverFrames).toHaveLength(2);
    for (const [tag] of coverFrames) {
      expect(tag).toMatch(/\brelative\b/);
      expect(tag).toMatch(/\boverflow-hidden\b/);
    }

    const cssMatch = /\.cover-frame\s*\{([\s\S]*?)\}/.exec(
      fullscreenPlayerSource
    );
    expect(cssMatch).not.toBeNull();
    const cssBody = cssMatch?.[1] ?? "";
    expect(cssBody).toMatch(/position\s*:\s*relative\s*;/);
    expect(cssBody).toMatch(/overflow\s*:\s*hidden\s*;/);
    expect(cssBody).toMatch(/isolation\s*:\s*isolate\s*;/);
  });

  it("resets coverTransition to 'none' when toggling borderless fullscreen mode", () => {
    expect(fullscreenPlayerSource).toMatch(/borderless\s*!==\s*prevIsBorderless/);
  });
});
