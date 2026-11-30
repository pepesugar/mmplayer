import { describe, expect, it } from "vitest";
import { INITIAL_TRACKS } from "$lib/api/mockData";
import { PlayerStore } from "./player.svelte";

describe("PlayerStore.enqueueTrack", () => {
  it("starts playback when queue is empty and appends subsequent tracks", () => {
    const store = new PlayerStore();
    try {
      const [first, second] = INITIAL_TRACKS;

      store.enqueueTrack(first);
      expect(store.queueIds).toEqual([first.id]);
      expect(store.activeTrackId).toBe(first.id);
      expect(store.playbackState).toBe("playing");

      store.enqueueTrack(second);
      expect(store.queueIds).toEqual([first.id, second.id]);
      expect(store.activeTrackId).toBe(first.id);
    } finally {
      store.destroy();
    }
  });
});

describe("PlayerStore shuffle playback", () => {
  it("picks a random first track instead of always starting at index 0", () => {
    const store = new PlayerStore();
    try {
      const firstIds = new Set<number>();
      for (let i = 0; i < 15; i += 1) {
        store.playTracks(INITIAL_TRACKS, 0, { shuffle: true });
        if (store.activeTrackId !== null) {
          firstIds.add(store.activeTrackId);
        }
      }
      expect(store.shuffle).toBe(true);
      expect(firstIds.size).toBeGreaterThan(1);
    } finally {
      store.destroy();
    }
  });
});
