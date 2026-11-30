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
